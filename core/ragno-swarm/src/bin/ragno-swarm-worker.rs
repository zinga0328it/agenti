use ed25519_dalek::SigningKey;
use ragno_swarm::{
    identity::{Client, SshTransport},
    worker::{Report, Worker, MAX_MESSAGES, MAX_MESSAGE_BYTES},
    Adapter,
};
use std::{
    fs::File,
    io::{self, BufRead, Read, Write},
    net::Ipv6Addr,
    path::PathBuf,
    sync::mpsc::{self, RecvTimeoutError},
    time::Duration,
};
use zeroize::Zeroizing;

const EXCHANGE_TIMEOUT: Duration = Duration::from_secs(5);
const INPUT_TIMEOUT: Duration = Duration::from_secs(30);

enum Input {
    Frame(Vec<u8>),
    TooLarge,
    Incomplete,
    Io,
}

fn read_input(sender: mpsc::SyncSender<Input>) {
    let stdin = io::stdin();
    let mut reader = stdin.lock();
    let mut frame = Vec::new();
    loop {
        let available = match reader.fill_buf() {
            Ok(data) => data,
            Err(_) => {
                let _ = sender.send(Input::Io);
                return;
            }
        };
        if available.is_empty() {
            if !frame.is_empty() {
                let _ = sender.send(Input::Incomplete);
            }
            return;
        }
        let n = available
            .iter()
            .position(|b| *b == b'\n')
            .map_or(available.len(), |i| i + 1);
        if frame.len() + n > MAX_MESSAGE_BYTES {
            let _ = sender.send(Input::TooLarge);
            return;
        }
        frame.extend_from_slice(&available[..n]);
        let complete = frame.last() == Some(&b'\n');
        reader.consume(n);
        if complete
            && sender
                .send(Input::Frame(std::mem::take(&mut frame)))
                .is_err()
        {
            return;
        }
    }
}

fn report(output: &mut impl Write, value: &Report) -> io::Result<()> {
    serde_json::to_writer(&mut *output, value)?;
    output.write_all(b"\n")?;
    output.flush()
}

fn setup() -> Result<Worker<SshTransport>, &'static str> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.len() != 6 {
        return Err("invalid_configuration");
    }
    let host: Ipv6Addr = args[0]
        .to_str()
        .and_then(|s| s.parse().ok())
        .ok_or("invalid_configuration")?;
    let port: u16 = args[1]
        .to_str()
        .and_then(|s| s.parse().ok())
        .ok_or("invalid_configuration")?;
    let user = args[2].to_str().ok_or("invalid_configuration")?.to_owned();
    let identity_file = PathBuf::from(&args[3]);
    let known_hosts = PathBuf::from(&args[4]);
    let key_file = PathBuf::from(&args[5]);
    if !key_file.is_absolute() {
        return Err("invalid_configuration");
    }
    let mut key_hex = Zeroizing::new(Vec::new());
    File::open(key_file)
        .map_err(|_| "key_unavailable")?
        .take(66)
        .read_to_end(&mut key_hex)
        .map_err(|_| "key_unavailable")?;
    if key_hex.last() == Some(&b'\n') {
        key_hex.pop();
    }
    let mut key_bytes = Zeroizing::new([0u8; 32]);
    hex::decode_to_slice(&*key_hex, &mut *key_bytes).map_err(|_| "invalid_key")?;
    let transport = SshTransport {
        host,
        port,
        user,
        identity_file,
        known_hosts,
        timeout: EXCHANGE_TIMEOUT,
    };
    let client = Client::new(
        transport,
        SigningKey::from_bytes(&key_bytes),
        EXCHANGE_TIMEOUT,
    )
    .map_err(|_| "invalid_configuration")?;
    Ok(Worker::new(Adapter::new(client)))
}

fn run() -> io::Result<bool> {
    let stdout = io::stdout();
    let mut output = stdout.lock();
    let mut worker = match setup() {
        Ok(worker) => worker,
        Err(error) => {
            report(&mut output, &Report::failure(None, error, "not_attempted"))?;
            return Ok(false);
        }
    };
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let (sender, receiver) = mpsc::sync_channel(1);
    std::thread::spawn(move || read_input(sender));
    for _ in 0..MAX_MESSAGES {
        let input = match receiver.recv_timeout(INPUT_TIMEOUT) {
            Ok(input) => input,
            Err(RecvTimeoutError::Disconnected) => return Ok(true),
            Err(RecvTimeoutError::Timeout) => {
                report(
                    &mut output,
                    &Report::failure(None, "input_timeout", "not_attempted"),
                )?;
                return Ok(false);
            }
        };
        match input {
            Input::Frame(frame) => report(&mut output, &runtime.block_on(worker.handle(&frame)))?,
            Input::TooLarge | Input::Incomplete | Input::Io => {
                let error = match input {
                    Input::TooLarge => "message_too_large",
                    Input::Incomplete => "incomplete_message",
                    Input::Io => "input_error",
                    Input::Frame(_) => unreachable!(),
                };
                report(&mut output, &Report::failure(None, error, "not_attempted"))?;
                return Ok(false);
            }
        }
    }
    Ok(true)
}

fn main() {
    match run() {
        Ok(true) => {}
        Ok(false) => std::process::exit(1),
        Err(_) => {
            eprintln!("errore I/O del worker");
            std::process::exit(1);
        }
    }
}
