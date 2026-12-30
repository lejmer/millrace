//! Launch the IDE's own headless starter. All writable profile paths and
//! the project under test belong to this invocation.
use super::{Ide, Result};
use crate::sources;
use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub(super) fn launch(ide: &Ide, root: &Path, sandbox: &Path) -> Result<()> {
    let source = root.join("examples/sundvik");
    let project = sandbox.join("sundvik");

    for relative in sources::discover(&source)? {
        let path = project.join(&relative);

        fs::create_dir_all(path.parent().unwrap())?;
        fs::copy(source.join(relative), path)?;
    }

    let home = ide.home.to_str().ok_or("Invalid IDE path")?;

    let mut args = ide
        .launch
        .additional_jvm_arguments
        .iter()
        .filter(|s| !s.starts_with("-Dsplash") && !s.starts_with("-Didea.paths.selector"))
        .map(|s| s.replace("%IDE_HOME%", home))
        .collect::<Vec<_>>();

    args.extend([
        format!("-Didea.home.path={home}"),
        "-Djava.awt.headless=true".to_owned(),
        "-Didea.initially.ask.config=false".to_owned(),
        "-Djava.nio.file.spi.DefaultFileSystemProvider=com.intellij.platform.core.nio.fs.MultiRoutingFileSystemProvider".to_owned(),
        "-Xmx1536m".to_owned(),
    ]);

    for dir in ["plugins", "config", "system", "log"] {
        args.push(format!("-Didea.{dir}.path={}", sandbox.join(dir).display()));
    }

    args.extend([
        "-cp".to_owned(),
        ide.classpath()?,
        ide.launch.main_class.clone(),
        "millrace-test".to_owned(),
        project.display().to_string(),
    ]);

    let file = sandbox.join("java.args");

    let lines = args
        .into_iter()
        .map(|arg| format!("\"{}\"\n", arg.replace('\\', "/").replace('"', "\\\"")))
        .collect::<String>();

    fs::write(&file, lines)?;

    eprintln!("Testing the installed plugin in an isolated IDE");

    let log = fs::File::create(sandbox.join("test.log"))?;

    let mut command = Command::new(ide.java());

    // Keep JetBrains' instance discovery files out of the user's normal profile.
    if cfg!(windows) {
        command
            .env("APPDATA", sandbox.join("roaming"))
            .env("LOCALAPPDATA", sandbox.join("local"));
    }

    let mut child = command
        .arg(format!("@{}", file.display()))
        .current_dir(sandbox)
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log)
        .spawn()?;

    let deadline = Instant::now() + Duration::from_secs(150);

    loop {
        if let Some(status) = child.try_wait()? {
            if let Ok(error) = fs::read_to_string(project.join("failed")) {
                return Err(error.into());
            }

            if !status.success() || !project.join("passed").is_file() {
                return Err(format!("IDE test did not finish ({status}). Check test.log.").into());
            }

            eprintln!("JetBrains editor checks passed");

            return Ok(());
        }

        if Instant::now() >= deadline {
            child.kill()?;
            child.wait()?;

            return Err("IDE test timed out".into());
        }

        std::thread::sleep(Duration::from_millis(100));
    }
}
