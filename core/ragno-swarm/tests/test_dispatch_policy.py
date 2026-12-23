import importlib.util
from importlib.machinery import SourceFileLoader
import json
import sys
import types
import unittest
from pathlib import Path
from unittest.mock import patch


SCRIPT = Path(__file__).parents[1] / "deploy" / "dispatch-job"


class DispatchPolicyTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        verifier = types.ModuleType("verify_permit")
        verifier.verify_envelope = lambda frame: frame
        with patch.dict(sys.modules, {"verify_permit": verifier}):
            loader = SourceFileLoader("ragno_dispatch_job", str(SCRIPT))
            spec = importlib.util.spec_from_loader(loader.name, loader)
            cls.dispatcher = importlib.util.module_from_spec(spec)
            spec.loader.exec_module(cls.dispatcher)

    def test_plain_description_is_read_only(self):
        mode, task, paths, service = self.dispatcher.parse_task(
            "Diagnose GPS photo upload without modifying the project"
        )
        self.assertEqual(mode, "read_only")
        self.assertEqual(task, "Diagnose GPS photo upload without modifying the project")
        self.assertEqual(paths, [])
        self.assertIsNone(service)

    def test_snapshot_secret_filter_fails_closed(self):
        for value in (
            b'API_KEY="NOT_A_SECRET_PLACEHOLDER_VALUE_0123456789"',
            b'let url = "postgres://user:PLACEHOLDER_VALUE@db.invalid/app";',
            b'let token = "Bearer PLACEHOLDER_TOKEN_VALUE_0123456789";',
        ):
            with self.subTest(value=value):
                self.assertTrue(self.dispatcher.contains_secret_material(value))
        self.assertFalse(self.dispatcher.contains_secret_material(b"pub struct Geolocation { latitude: f64 }"))

    def test_snapshot_candidates_are_deduplicated_by_relative_path(self):
        source = Path("/tmp/source/rust/Cargo.toml")
        candidates = [
            (source, "rust/Cargo.toml", None),
            (source, "rust/Cargo.toml", None),
            (Path("/tmp/source/rust/src/lib.rs"), "rust/src/lib.rs", None),
        ]
        result = self.dispatcher.unique_source_candidates(candidates)
        self.assertEqual([item[1] for item in result], ["rust/Cargo.toml", "rust/src/lib.rs"])

    def test_service_snapshot_keeps_executable_metadata_not_environment(self):
        unit = (
            "[Service]\n"
            "User=ragno\n"
            "ExecStart=/usr/bin/fiberspider-api --api-key=do-not-copy-this-value\n"
            "Environment=DATABASE_URL=do-not-copy-this-value\n"
            "EnvironmentFile=/etc/photaxon/runtime.env\n"
        ).encode()
        sanitized = self.dispatcher.sanitize_service_unit(unit).decode()
        self.assertIn("User=ragno", sanitized)
        self.assertIn("ExecStart=/usr/bin/fiberspider-api", sanitized)
        self.assertNotIn("do-not-copy-this-value", sanitized)
        self.assertNotIn("Environment=", sanitized)
        self.assertNotIn("EnvironmentFile=", sanitized)

    def test_change_requires_explicit_apply_and_fixed_service(self):
        request = (
            '{"mode":"change","task":"fix validation","apply":true,'
            '"allowed_paths":["rust/src/api/cabinets.rs"],'
            '"service":"photaxon-api.service"}'
        )
        self.assertEqual(
            self.dispatcher.parse_task(request),
            ("change", "fix validation", ["rust/src/api/cabinets.rs"], "photaxon-api.service"),
        )
        with self.assertRaises(ValueError):
            self.dispatcher.parse_task(request.replace('"apply":true', '"apply":false'))
        with self.assertRaises(ValueError):
            self.dispatcher.parse_task(request.replace("photaxon-api.service", "sshd.service"))

    def test_change_paths_must_be_rust_source_files(self):
        for path in ["db/migrations/018.sql", "secrets/runtime.env", "rust/src/../main.rs"]:
            request = (
                '{"mode":"change","task":"task","apply":true,'
                f'"allowed_paths":["{path}"],'
                '"service":"photaxon-api.service"}'
            )
            with self.subTest(path=path), self.assertRaises(ValueError):
                self.dispatcher.parse_task(request)

    def test_read_only_prompt_never_grants_write_tools(self):
        prompt = self.dispatcher.build_prompt("read_only", "diagnose", [], None)
        self.assertIn("READ-ONLY", prompt)
        self.assertIn("Non modificare file", prompt)

    def test_read_only_prompt_uses_requested_task_and_valid_analysis_schema(self):
        import tempfile

        task = "analizza la gestione degli armadi"
        prompt = self.dispatcher.build_prompt("read_only", task, [], None)
        self.assertIn(task, prompt)
        self.assertNotIn("diagnosi del problema GPS delle fotografie", prompt)
        self.assertIn("esattamente le sei chiavi", prompt)
        example = prompt.split("Esempio di struttura: ", 1)[1]
        analysis, _ = json.JSONDecoder().raw_decode(example)
        with tempfile.TemporaryDirectory() as temporary:
            snapshot = Path(temporary)
            source = snapshot / "rust/src/lib.rs"
            source.parent.mkdir(parents=True)
            source.write_text("pub fn cabinet() {}\n")
            citation = {"path": "rust/src/lib.rs", "line": 1, "quote": "pub fn cabinet()"}
            analysis["files_inspected"] = [citation["path"]]
            analysis["evidence"] = [citation]
            analysis["findings"][0]["evidence"] = [citation]
            manifest = {citation["path"]: {"line_count": 1}}
            self.assertEqual(
                self.dispatcher.validate_analysis(json.dumps(analysis), manifest, snapshot),
                analysis,
            )
            analysis["status"] = "runner_completed"
            with self.assertRaises(self.dispatcher.InvalidAnalysis):
                self.dispatcher.validate_analysis(json.dumps(analysis), manifest, snapshot)

    def test_runner_bounds_tmpfs_without_truncating_package_extraction(self):
        runner = (SCRIPT.parent / "run-job").read_text()
        self.assertIn("size=512m", runner)
        self.assertNotIn("ulimit -f 256", runner)
        self.assertIn("--silent", runner)
        self.assertIn("--no-color", runner)

    def test_change_requires_active_allowlisted_service_target(self):
        active = types.SimpleNamespace(
            returncode=0,
            stdout=(
                b"LoadState=loaded\nActiveState=active\n"
                b"ExecStart={ path=/home/ragno/apps/photaxon/rust/target/release/fiberspider-api ; argv[]=... }\n"
            ),
        )
        with patch.object(self.dispatcher.subprocess, "run", return_value=active):
            self.assertTrue(self.dispatcher.service_targets_binary(
                "photaxon-api.service",
                Path("/home/ragno/apps/photaxon/rust/target/release/fiberspider-api"),
            ))
        inactive = types.SimpleNamespace(
            returncode=0,
            stdout=b"LoadState=loaded\nActiveState=inactive\nExecStart={ path=/other }\n",
        )
        with patch.object(self.dispatcher.subprocess, "run", return_value=inactive):
            self.assertFalse(self.dispatcher.service_targets_binary(
                "photaxon-api.service",
                Path("/home/ragno/apps/photaxon/rust/target/release/fiberspider-api"),
            ))

    def test_evidence_must_match_source_line(self):
        import tempfile

        with tempfile.TemporaryDirectory() as temporary:
            snapshot = Path(temporary)
            source = snapshot / "rust/src/api/cabinets.rs"
            source.parent.mkdir(parents=True)
            source.write_text("let latitude = number_field(input, \"latitude\")?;\n")
            manifest = {"rust/src/api/cabinets.rs": {"line_count": 1}}
            valid = {
                "schema_version": 1,
                "summary": "Coordinate validation is delegated to number_field.",
                "files_inspected": ["rust/src/api/cabinets.rs"],
                "evidence": [{
                    "path": "rust/src/api/cabinets.rs",
                    "line": 1,
                    "quote": "number_field(input, \"latitude\")",
                }],
                "findings": [{
                    "title": "GPS field parser",
                    "severity": "info",
                    "explanation": "The input path uses the shared numeric parser.",
                    "evidence": [{
                        "path": "rust/src/api/cabinets.rs",
                        "line": 1,
                        "quote": "number_field(input, \"latitude\")",
                    }],
                }],
                "unknowns": [],
            }
            parsed = self.dispatcher.validate_analysis(
                json.dumps(valid), manifest, snapshot
            )
            self.assertEqual(parsed["findings"][0]["evidence"][0]["line"], 1)
            fenced = self.dispatcher.validate_analysis(
                "```json\n" + json.dumps(valid) + "\n```", manifest, snapshot
            )
            self.assertEqual(fenced["summary"], valid["summary"])
            valid["evidence"] = []
            with self.assertRaises(self.dispatcher.InvalidAnalysis):
                self.dispatcher.validate_analysis(json.dumps(valid), manifest, snapshot)
            valid["evidence"] = [{
                "path": "rust/src/api/cabinets.rs",
                "line": 1,
                "quote": "number_field(input, \"latitude\")",
            }]
            valid["findings"][0]["evidence"][0]["quote"] = "invented source line"
            with self.assertRaises(self.dispatcher.InvalidAnalysis):
                self.dispatcher.validate_analysis(
                    json.dumps(valid), manifest, snapshot
                )


if __name__ == "__main__":
    unittest.main()
