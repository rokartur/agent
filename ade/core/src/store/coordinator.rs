//! Local coordinator files live under the application store, outside the project.
use super::{Store, fs, io, private_file, valid_session_id, write_private_bytes};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

fn directory(path: &Path) -> io::Result<()> {
    #[cfg_attr(windows, allow(unused_mut))]
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    match builder.create(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists && path.symlink_metadata()?.is_dir() => Ok(()),
        Err(error) => Err(error),
    }
}

impl Store {
    pub fn prepare_coordinator(&self, id: &str) -> Result<PathBuf, String> {
        if !valid_session_id(id) {
            return Err("Invalid coordinator ID.".into());
        }
        let dir = self.coordinator_dir(id);
        for path in [self.root.join("coordinators"), dir.clone(), dir.join("reports")] {
            directory(&path).map_err(|error| format!("Cannot prepare {}: {error}", path.display()))?;
        }
        for (file, initial) in [("AGENTS.md", "# Coordinator rules\n"), ("CREW.md", ""), ("NOTES.md", "")] {
            let path = dir.join(file);
            match private_file().create_new(true).open(&path) {
                Ok(mut created) => created.write_all(initial.as_bytes()).map_err(|error| format!("Cannot write {file}: {error}"))?,
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists && path.symlink_metadata().is_ok_and(|meta| meta.is_file()) => {}
                Err(error) => return Err(format!("Cannot prepare {file}: {error}")),
            }
        }
        Ok(dir)
    }

    pub fn coordinator_rules(&self, id: &str, crew: bool) -> Result<(PathBuf, String), String> {
        let dir = self.prepare_coordinator(id)?;
        let name = if crew { "CREW.md" } else { "AGENTS.md" };
        let mut rules = String::new();
        const LIMIT: u64 = 64 * 1024;
        fs::File::open(dir.join(name)).and_then(|file| file.take(LIMIT + 1).read_to_string(&mut rules)).map_err(|error| format!("Cannot read {name}: {error}"))?;
        if rules.len() as u64 > LIMIT {
            return Err(format!("Keep {name} under 64 KiB."));
        }
        Ok((dir, rules))
    }

    pub fn save_crew_report(&self, parent: &str, child: &str, title: &str, text: &str) -> Result<(), String> {
        if !valid_session_id(child) {
            return Err("Invalid crew ID.".into());
        }
        let slug: String = title.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c.to_ascii_lowercase() } else { '-' }).take(40).collect();
        let path = self.prepare_coordinator(parent)?.join("reports").join(format!("{slug}-{child}.md"));
        write_private_bytes(&path, format!("# {title}\n\n{text}\n").as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coordinator_preserves_edits_and_stores_reports_in_its_own_folder() {
        let root = super::super::tests::temp_dir("coordinator-files");
        let store = Store::open(&root).unwrap();
        let dir = store.prepare_coordinator("a").unwrap();
        fs::write(dir.join("CREW.md"), "Use this rule").unwrap();
        fs::write(dir.join("NOTES.md"), "Remember this").unwrap();
        assert_eq!(store.coordinator_rules("a", true).unwrap().1, "Use this rule");
        assert!(store.prepare_coordinator("../other").is_err());
        store.save_crew_report("a", "child", "../Task", "Finished").unwrap();
        assert_eq!(fs::read_to_string(dir.join("reports/---task-child.md")).unwrap(), "# ../Task\n\nFinished\n");
        assert_eq!(fs::read_to_string(dir.join("NOTES.md")).unwrap(), "Remember this");
        #[cfg(unix)]
        {
            fs::remove_file(dir.join("CREW.md")).unwrap();
            std::os::unix::fs::symlink(dir.join("NOTES.md"), dir.join("CREW.md")).unwrap();
            assert!(store.coordinator_rules("a", true).is_err());
        }
        drop(store);
        fs::remove_dir_all(root).unwrap();
    }
}
