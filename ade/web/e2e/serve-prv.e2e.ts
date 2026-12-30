import { execFile } from "node:child_process";
import { readFileSync, unlinkSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, test } from "./serve-fixture";

function prompt({ home, cwd, env }: { home: string; cwd: string; env: NodeJS.ProcessEnv }, model: string) {
  return new Promise<{ stdout: string; stderr: string; ok: boolean }>((resolve, reject) => {
    const agent = join(home, "bin", process.platform === "win32" ? "agent.exe" : "agent");
    const child = execFile(
      agent,
      ["--model", model, "-p", "ping"],
      { cwd, env, timeout: 15000 },
      (error, stdout, stderr) => {
        if (error?.killed) return reject(error);
        resolve({ ok: !error, stdout, stderr });
      },
    );
    child.stdin?.end();
  });
}

test("PRV-04: installed agy and muse list and serve turns, uninstall invalidates cached models", async ({ shared }) => {
  test.skip(process.platform === "win32", "Uses POSIX executable shims");
  const script = join(shared.home, "bridge.cjs");
  writeFileSync(
    script,
    `
  const send = message => console.log(JSON.stringify({jsonrpc:'2.0',...message}));
  require('node:readline').createInterface({input:process.stdin}).on('line',line=>{
    const {id,method}=JSON.parse(line);
    if(id===undefined)return;
    const respond = result => send({id,result});
    const sessionId='scenario',turnId='turn';
    switch(method){
      case 'initialize': return respond({schema:{version:1},protocolVersion:1});
      case 'session/new': return respond({sessionId,configOptions:[{id:'model',options:[{value:'fixture',name:'Demo'}]}]});
      case 'session/prompt':
        send({method:'session/update',params:{sessionId,update:{sessionUpdate:'agent_message_chunk',content:{type:'text',text:'agy-ok'}}}});
        return respond({stopReason:'end_turn'});
      case 'model/list':return respond({models:[{modelId:'fixture',displayLabel:'Demo'}]});
      case 'session/start':return respond({session:{sessionId}});
      case 'turn/start':
        respond({turnId});
        send({method:'item/completed',params:{sessionId,item:{turnId,itemId:'item',kind:'agentMessage',text:'muse-ok'}}});
        return send({method:'turn/completed',params:{sessionId,turnId,terminal:'completed'}});
      default: return respond({});
    }
  });
  `,
  );
  const programs = [
    ["agy", "antigravity"],
    ["muse", "muse-code"],
  ] as const;
  for (const [name] of programs)
    writeFileSync(join(shared.home, "bin", name), `#!/bin/sh\nexec "${process.execPath}" "${script}" "$@"\n`, {
      mode: 0o755,
    });
  const cache = join(shared.home, ".agents", "cache", "models.json");
  for (const [name, provider] of programs) {
    const run = await prompt(shared, provider + "/fixture");
    expect(run, run.stderr).toMatchObject({ ok: true, stdout: expect.stringContaining(name + "-ok") });
    expect(readFileSync(cache, "utf8")).toContain(provider + "/fixture");
  }
  for (const [name] of programs) unlinkSync(join(shared.home, "bin", name));
  for (const [, provider] of programs) {
    const run = await prompt(shared, provider + "/fixture");
    expect(run).toMatchObject({ ok: false, stderr: expect.stringContaining("no account lists this model") });
    expect(readFileSync(cache, "utf8")).not.toContain(provider + "/fixture");
  }
});
