//! Running another program.

use std::{
    io::{self, BufRead, BufReader, Read, Write},
    process::{Command, Output, Stdio},
    sync::mpsc,
    thread::{self, JoinHandle},
    time::Duration,
};

/// Ask something about each of these at the same time. The answers come in the order they're in.
pub fn at_once<T: Sync, A: Send>(all: &[T], ask: impl Fn(&T) -> A + Sync) -> Vec<A> {
    let ask = &ask;
    thread::scope(|scope| {
        // all of them have to be started before the first one is waited for
        let asked: Vec<_> = all
            .iter()
            .map(|one| scope.spawn(move || ask(one)))
            .collect();
        let answers = asked.into_iter();
        answers
            .map(|answer| answer.join().expect("asking doesn't panic"))
            .collect()
    })
}

/// Run a program, give it its input and keep what it prints. None means it ran past the time and was stopped.
pub fn within(
    command: &mut Command,
    input: Option<&str>,
    limit: Duration,
) -> io::Result<Option<Output>> {
    let stdin = if input.is_some() {
        Stdio::piped()
    } else {
        Stdio::null()
    };
    let mut child = command
        .stdin(stdin)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    if let (Some(input), Some(mut pipe)) = (input.map(str::to_owned), child.stdin.take()) {
        // its own thread, so a program that prints before it has read can't hang us both
        thread::spawn(move || pipe.write_all(input.as_bytes()));
    }
    let printed = read_all(child.stdout.take().expect("stdout is piped"));
    let complaints = read_all(child.stderr.take().expect("stderr is piped"));
    let (send, receive) = mpsc::channel();
    thread::spawn(move || {
        let both = [printed, complaints].map(|pipe| pipe.join().expect("reading doesn't panic"));
        let _ = send.send(both);
    });
    let Ok([printed, complaints]) = receive.recv_timeout(limit) else {
        child.kill()?;
        child.wait()?;
        return Ok(None);
    };
    Ok(Some(Output {
        status: child.wait()?,
        stdout: printed?,
        stderr: complaints?,
    }))
}

/// Start a program, give back the first line it prints and leave it running. None means that nothing
/// came in time and it was stopped, and an empty line that it ended without printing one.
pub fn first_line(command: &mut Command, limit: Duration) -> io::Result<Option<String>> {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // its own group, so whatever stops us leaves it alone
        command.process_group(0);
    }
    // only its output is a pipe. One that kept ours would keep Claude waiting until it's gone.
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let pipe = child.stdout.take().expect("stdout is piped");
    let (send, receive) = mpsc::channel();
    thread::spawn(move || {
        let mut line = String::new();
        let read = BufReader::new(pipe).read_line(&mut line);
        let _ = send.send(read.map(|_| line));
    });
    let Ok(line) = receive.recv_timeout(limit) else {
        child.kill()?;
        child.wait()?;
        return Ok(None);
    };
    Ok(Some(line?.trim_end().to_owned()))
}

/// Each pipe has its own thread, so a program that fills one while the other is read can't hang us both.
fn read_all(mut pipe: impl Read + Send + 'static) -> JoinHandle<io::Result<Vec<u8>>> {
    thread::spawn(move || {
        let mut read = Vec::new();
        pipe.read_to_end(&mut read).map(|_| read)
    })
}
