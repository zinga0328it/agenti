import Lean

namespace Swarm

inductive Scope where
  | lab
  | reserved
  deriving DecidableEq

structure Policy where
  agent : String
  workspace : String
  scope : Scope

structure Job where
  id : String
  agent : String
  workspace : String

def Allowed (p : Policy) (j : Job)
    (signatureValid : Bool) : Prop :=
  j.agent = p.agent ∧
  j.workspace = p.workspace ∧
  (p.scope = .lab ∨ signatureValid = true)

theorem workspace_isolation
    (p : Policy) (j : Job) (s : Bool)
    (h : Allowed p j s) :
    j.workspace = p.workspace :=
  h.2.1

theorem reserved_requires_signature
    (p : Policy) (j : Job) (s : Bool)
    (h : Allowed p j s)
    (hs : p.scope = .reserved) :
    s = true := by
  cases h.2.2 with
  | inl ordinary => simp [hs] at ordinary
  | inr signed => exact signed

def Reserve (id : String)
    (before after : List String) : Prop :=
  id ∉ before ∧ after = id :: before

theorem no_duplicate_reservation
    (id : String)
    (before after final : List String)
    (h1 : Reserve id before after)
    (h2 : Reserve id after final) :
    False := by
  apply h2.1
  rw [h1.2]
  simp

end Swarm
