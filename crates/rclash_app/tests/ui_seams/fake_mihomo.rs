// Linux executes the verified file by descriptor. A shebang interpreter cannot
// reopen that descriptor after exec, so embed the fixture in a native launcher.
use std::os::unix::process::CommandExt;
use std::process::Command;

fn main() {
    let error = Command::new("python3")
        .args(["-c", include_str!("fake_mihomo.py")])
        .args(std::env::args_os().skip(1))
        .exec();
    panic!("cannot launch fixture: {}", error);
}
