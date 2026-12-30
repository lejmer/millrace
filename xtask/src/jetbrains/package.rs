use super::{Ide, Result};
use crate::editor;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

pub(super) struct Build<'a> {
    pub root: &'a Path,
    pub ide: &'a Ide,
    pub temp: &'a Path,
    pub compiler: &'a Path,
}

impl Build<'_> {
    fn compile(&self, source: &str, dependency: Option<&Path>, output: &Path) -> Result<()> {
        let src = self.root.join("clients/jetbrains/src").join(source);
        let classes = self.temp.join(source);
        let mut cp = self.ide.classpath()?;

        if let Some(jar) = dependency {
            let paths = std::env::split_paths(&cp).chain(std::iter::once(jar.to_owned()));

            cp = std::env::join_paths(paths)?.into_string().map_err(|_| "Invalid SDK path")?;
        }

        // Even a single product classpath can exceed the Windows command line limit.
        let args = self.temp.join("compiler.args");

        fs::write(&args, format!("-classpath \"{}\"", cp.replace('\\', "/")))?;

        editor::step(
            &format!("Compiling JetBrains {source}"),
            Command::new(self.ide.java())
                .arg("-cp")
                .arg(self.compiler)
                .args([
                    "org.jetbrains.kotlin.cli.jvm.K2JVMCompiler",
                    "-no-stdlib",
                    "-no-reflect",
                    // The experimental reader uses the terminally deprecated
                    // Unsafe.invokeCleaner on JBR 25. Use Kotlin's standard reader.
                    "-Xuse-fast-jar-file-system=false",
                    "-Werror",
                    "-jvm-target",
                    "21",
                    "-language-version",
                    "2.4",
                    "-api-version",
                    "2.4",
                ])
                .arg(format!("@{}", args.display()))
                .arg("-d")
                .arg(&classes)
                .arg(src.join("kotlin")),
        )?;

        let descriptor = "META-INF/plugin.xml";

        let xml =
            fs::read_to_string(src.join("resources").join(descriptor))?.replace("@VERSION@", env!("CARGO_PKG_VERSION"));

        fs::create_dir_all(output.parent().unwrap())?;

        let mut jar = ZipWriter::new(File::create(output)?);

        jar.start_file(descriptor, SimpleFileOptions::default())?;
        jar.write_all(xml.as_bytes())?;
        add_tree(&mut jar, &classes, Path::new(""))?;

        if dependency.is_none() {
            add_tree(&mut jar, &self.root.join("stdlib"), Path::new("std"))?;
        }

        jar.finish()?;

        Ok(())
    }

    pub fn test_plugin(&self, plugins: &Path, installed: &Path) -> Result<()> {
        self.compile(
            "test",
            Some(&installed.join("lib/millrace.jar")),
            &plugins.join("millrace-test/lib/tests.jar"),
        )
    }

    pub fn bundle(&self, binary: &Path) -> Result<PathBuf> {
        let jar = self.temp.join("millrace.jar");

        self.compile("main", None, &jar)?;

        let out = self.root.join("target").join(format!(
            "millrace-jetbrains-{}-{}.zip",
            std::env::consts::OS,
            std::env::consts::ARCH
        ));

        let mut tmp = tempfile::NamedTempFile::new_in(self.temp)?;
        let mut zip = ZipWriter::new(tmp.as_file_mut());

        zip.start_file("millrace/lib/millrace.jar", SimpleFileOptions::default())?;
        io::copy(&mut File::open(jar)?, &mut zip)?;

        zip.start_file(
            format!("millrace/bin/millrace-lsp{}", std::env::consts::EXE_SUFFIX),
            SimpleFileOptions::default().unix_permissions(0o755),
        )?;

        io::copy(&mut File::open(binary)?, &mut zip)?;
        zip.start_file("millrace/.millrace-plugin", SimpleFileOptions::default())?;
        zip.write_all(b"dev.millrace.language\n")?;
        zip.finish()?;
        tmp.persist(&out)?;

        Ok(out)
    }
}

fn add_tree(zip: &mut ZipWriter<File>, root: &Path, dir: &Path) -> Result<()> {
    let mut entries = fs::read_dir(root.join(dir))?.collect::<io::Result<Vec<_>>>()?;

    entries.sort_by_key(|e| e.file_name());

    for entry in entries {
        let path = dir.join(entry.file_name());
        let kind = entry.file_type()?;

        if kind.is_dir() {
            add_tree(zip, root, &path)?;
        } else if kind.is_file() && (!dir.starts_with("std") || path.extension().is_some_and(|ext| ext == "mr")) {
            zip.start_file(path.to_string_lossy().replace('\\', "/"), SimpleFileOptions::default())?;
            io::copy(&mut File::open(entry.path())?, zip)?;
        }
    }

    Ok(())
}

pub(super) fn install(archive: &Path, plugins: &Path) -> Result<PathBuf> {
    fs::create_dir_all(plugins)?;

    let temp = tempfile::Builder::new().prefix(".millrace-").tempdir_in(plugins)?;

    ZipArchive::new(File::open(archive)?)?.extract(temp.path())?;

    let dest = plugins.join("millrace");
    let previous = temp.path().join("previous");
    let replace = dest.try_exists()?;

    if replace {
        if dest.symlink_metadata()?.file_type().is_symlink()
            || fs::read_to_string(dest.join(".millrace-plugin")).as_deref().ok() != Some("dev.millrace.language\n")
        {
            return Err(format!("Will not replace an unmanaged directory at {}", dest.display()).into());
        }

        fs::rename(&dest, &previous).map_err(|e| format!("Close the IDE before updating {}: {e}", dest.display()))?;
    }

    if let Err(error) = fs::rename(temp.path().join("millrace"), &dest) {
        if replace && fs::rename(&previous, &dest).is_err() {
            return Err(
                format!("Update failed ({error}). Previous plugin retained in {}", temp.keep().display()).into(),
            );
        }

        return Err(error.into());
    }

    Ok(dest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn install_and_upgrade_only_our_own_plugin() -> Result<()> {
        let project = tempfile::tempdir()?;
        let plugins = project.path().join("plugins");
        let archive = project.path().join("extension.zip");
        let mut zip = ZipWriter::new(File::create(&archive)?);

        zip.start_file("millrace/.millrace-plugin", SimpleFileOptions::default())?;
        zip.write_all(b"dev.millrace.language\n")?;
        zip.start_file("millrace/lib/millrace.jar", SimpleFileOptions::default())?;
        zip.write_all(b"current")?;
        zip.finish()?;

        let path = install(&archive, &plugins)?;
        let jar = path.join("lib/millrace.jar");

        fs::write(&jar, "older")?;
        install(&archive, &plugins)?;
        assert_eq!(fs::read_to_string(&jar)?, "current");

        fs::write(path.join(".millrace-plugin"), "another package")?;
        fs::write(&jar, "unrelated")?;
        assert!(install(&archive, &plugins).is_err());
        assert_eq!(fs::read_to_string(&jar)?, "unrelated");

        Ok(())
    }
}
