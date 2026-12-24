# Takes the fixes out and leaves the tests: every named test must then fail. Run at the repository's root.
def sub(p,a,b):
    s=open(p,newline='').read().replace('\r\n','\n'); assert s.count(a)>=1,(p,a); open(p,'w',newline='\n').write(s.replace(a,b,1))
p='ade/core/src/workspace/pull_request.rs'
sub(p,'    let Some(found) = of(dir) else {\n        command.current_dir(dir);\n        return None;\n    };','    let Some(found) = of(dir).filter(|_| false) else {\n        command.current_dir(dir);\n        return None;\n    };')
a='ade/core/src/agents/attach.rs'
sub(a,'            return job.processes();\n','            let _ = job.processes();\n')
sub(a,'            started.stop();\n','            let _ = || started.stop();\n')
sub(a,'"Another session started it. Open it with \\"Open Agent CLI session\\" in the command palette, which lets this app end it,"','"End it with /exit"')
sub('ade/core/src/workspace/layout.rs','checked.map(drop).map_err(|error| format!("{}: {error}", repo.rel))','checked.map(drop)')
sub('ade/core/src/agents/acp.rs','if pull_request::of(Path::new(cwd)).is_some() {','if false && pull_request::of(Path::new(cwd)).is_some() {')
sub('ade/core/src/agents/codex.rs','if let Some(found) = pull_request::of(Path::new(cwd)) {','if let Some(found) = pull_request::of(Path::new(cwd)).filter(|_| false) {')
sub('ade/core/src/workspace.rs','let run_cleanup = pull_request::of(&worktree.path).is_none() && will','let run_cleanup = will')
sub('ade/tauri/src/tool_settings/skills.rs','if ade_core::workspace::pull_request::of(&root).is_some() {','if false {')
sub('cli/src/agent/prompt.rs','if holds_pull_request(&root) {','if false && holds_pull_request(&root) {')
