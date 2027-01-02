//! Run one deterministic slice of a saved TypeScript workflow. The app supplies
//! already completed checkpoints over stdin. No host capabilities are installed.
use super::*;
use oxc::{
    allocator::Allocator,
    codegen::Codegen,
    parser::{ParseOptions, Parser},
    semantic::SemanticBuilder,
    span::SourceType,
    transformer::{TransformOptions, Transformer},
};
use std::io::Read;

const MIB: u64 = 1 << 20;
pub fn command() -> Result<(), String> {
    let mut body = String::new();
    std::io::stdin().lock().take(4 * MIB + 1).read_to_string(&mut body).map_err(|e| e.to_string())?;
    if body.len() as u64 > 4 * MIB {
        return Err("The workflow request exceeds 4 MiB.".into());
    }
    let request: Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    println!("{}", evaluate(request)?);
    Ok(())
}

fn compile(source: &str) -> Result<String, String> {
    if source.len() > 512 * 1024 {
        return Err("The workflow exceeds 512 KiB.".into());
    }
    let arena = Allocator::default();
    let parsed = Parser::new(&arena, source, SourceType::ts()).parse();
    if let Some(e) = parsed.diagnostics.first() {
        return Err(e.to_string());
    }
    let mut program = parsed.program;
    let semantic = SemanticBuilder::new().with_check_syntax_error(true).with_enum_eval(true).build(&program);
    if let Some(e) = semantic.diagnostics.first() {
        return Err(e.to_string());
    }
    let result = Transformer::new(&arena, Path::new("workflow.ts"), &TransformOptions::default()).build_with_scoping(semantic.semantic.into_scoping(), &mut program);
    if let Some(e) = result.diagnostics.first() {
        return Err(e.to_string());
    }
    let js = Codegen::new().build(&program).code;
    use oxc::{ast::ast::Statement, span::GetSpan};
    // Replace the export syntax only. A payload or template string can contain those words too.
    let options = ParseOptions { build_module_record: true, ..ParseOptions::default() };
    let parsed = Parser::new(&arena, &js, SourceType::mjs()).with_options(options).parse();
    if let Some(e) = parsed.diagnostics.first() {
        return Err(e.to_string());
    }
    if parsed.module_record.is_none_or(|record| !record.dynamic_imports.is_empty()) {
        return Err("Workflow scripts cannot load modules.".into());
    }
    let mut export = None;
    for statement in parsed.program.body.iter() {
        match statement {
            Statement::ExportDefaultDeclaration(item) => export = Some(item.span.start as usize..item.declaration.span().start as usize),
            statement if statement.is_module_declaration() => return Err("A workflow must be self-contained.".into()),
            _ => {}
        }
    }
    let mut output = js.clone();
    if let Some(span) = export {
        output.replace_range(span, "const __definition = ");
    } else {
        output.push_str("\nconst __definition = registered;");
    }
    Ok(output)
}

fn evaluate(mut request: Value) -> Result<Value, String> {
    let source = request.get_mut("source").ok_or("Missing workflow source.")?.take();
    let compiled = compile(source.as_str().ok_or("Expected a TypeScript workflow.")?)?;
    with_context(|ctx| {
        let js = format!(
            "(function(){{'use strict';\n{}\n{}\nreturn JSON.stringify(__advance(__definition,JSON.parse({})));}})()",
            include_str!("durable.js"),
            compiled,
            serde_json::to_string(&request.to_string()).map_err(|e| e.to_string())?
        );
        let text = ctx.eval::<String, _>(js).catch(&ctx).map_err(|error| format!("Cannot advance workflow: {error}"))?;
        if text.len() as u64 > MIB {
            return Err("The workflow checkpoint exceeds 1 MiB.".into());
        }
        serde_json::from_str(&text).map_err(|e| e.to_string())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn replay_skips_completed_code_and_holds_a_nested_pool_for_a_question() {
        let source = r#"
        type Input={name:string};
        const {workflow,step,within,ask,title,tags,subject,agent}=T3;
        export default workflow("release",{version:1,payload:Schema.Struct({name:Schema.String}),triggers:[T3.every("10 minutes")]},
        Effect.fn(function*(payload: Input){
            yield* title("Release "+payload.name);
            yield* tags(["delivery"]);yield* subject("issue/1");
            const note:string=yield* step("notes",{returns:Schema.String},Effect.succeed("ready"));
            const reply=yield* within("review",{limit:1},ask("ship",{title:note,choices:["Ship","Hold"]}));
            if(Option.isNone(reply))return yield* T3.stop("withdrawn");
            const review=yield* agent("review",{brief:"Check "+reply.value.choice});
            return review.value;
        }));"#;
        let run = |history: Value| evaluate(json!({"source":source,"payload":{"name":"x"},"history":history})).unwrap();
        let initial = run(json!({}));
        assert_eq!(initial["title"], "Release x");
        assert_eq!(initial["question"]["title"], "ready");
        assert_eq!(initial["pools"]["review"], 1);
        assert_eq!(initial["history"]["notes"], "ready");
        let next = run(json!({"notes":"retained","ship":{"choice":"Ship"}}));
        assert_eq!(next["agent"]["brief"], "Check Ship");
        assert_eq!(next["history"]["notes"], "retained");
        assert_eq!(run(json!({"ship":null}))["stopped"], "withdrawn");
        assert_eq!(run(json!({"ship":{"choice":"Ship"},"review":{"value":"OK"}}))["result"], "OK");
        assert!(evaluate(json!({"source":source,"payload":{"name":1}})).is_err());
        assert!(evaluate(json!({"source":source.replace("\"notes\"","\"@pool:notes\""),"payload":{"name":"x"}})).is_err());
    }

    #[test]
    fn replay_gets_its_own_copy_of_the_history_and_no_clock_outside_a_step() {
        let source = r#"export default T3.workflow("copy",{version:1},Effect.fn(function*(){
            const items=yield* T3.step("items",{},Effect.succeed([]));
            items.push("x");
            yield* T3.ask("confirm",{title:"Go?"});
            return items;
        }));"#;
        let first = evaluate(json!({"source":source})).unwrap();
        assert_eq!(first["history"]["items"], json!([]));
        let done = evaluate(json!({"source":source,"history":{"items":[],"confirm":"yes"}})).unwrap();
        assert_eq!((&done["result"], &done["history"]["items"]), (&json!(["x"]), &json!([])));

        let timed = |body: &str| evaluate(json!({"source":format!("export default T3.workflow(\"clock\",{{version:1}},Effect.fn(function*(){{{body}}}));")}));
        for read in ["Date.now()", "new Date()", "Math.random()", "(D => new D())(new Date(0).constructor)"] {
            let error = timed(&format!("return String({read});")).unwrap_err();
            assert!(error.contains("changes on every replay"), "{read}: {error}");
        }
        let saved = timed(r#"return yield* T3.step("now",{},Effect.sync(()=>[Date.now(),new Date().getTime(),Math.random()].every(Number.isFinite)));"#).unwrap();
        assert_eq!(saved["result"], true);
        assert_eq!(timed("return new Date(0).toISOString();").unwrap()["result"], "1970-01-01T00:00:00.000Z");
    }

    #[test]
    fn a_string_enum_lists_only_its_own_members() {
        let source = r#"enum Kind{Ship="ship"} export default T3.workflow("enum",{version:1},Effect.fn(function*(){return Object.keys(Kind);}));"#;
        assert_eq!(evaluate(json!({"source":source})).unwrap()["result"], json!(["Ship"]));
    }

    #[test]
    fn rejects_modules_and_enforces_code_limits_before_any_action() {
        for source in [
            "import './bad.js';export default 1;",
            "export default import('file.js')",
            "export default x; export const secret=0;",
            "export default 1; export {secret} from './bad.js';",
            "export default 1; export * from './bad.js';",
        ] {
            assert!(compile(source).is_err(), "{source}");
        }
        assert!(compile(&"a".repeat(512 * 1024 + 1)).is_err());
        let source = r#"export default T3.workflow("bounded",{version:1},Effect.fn(function*(){
       yield* T3.step("broken",{returns:Schema.Number},Effect.succeed("bad"));
    }));"#;
        let result = evaluate(json!({"source":source})).unwrap();
        assert_eq!(result["name"], "broken");
        assert!(result["failure"].as_str().unwrap().contains("Invalid workflow data"));
        assert!(result["history"]["broken"].is_null());
        let exposed = source.replace(r#"Effect.succeed("bad")"#, r#"Effect.succeed(typeof process==="undefined" && typeof require==="undefined" ? 1:0)"#);
        assert_eq!(evaluate(json!({"source":exposed})).unwrap()["history"]["broken"], 1);
        assert!(evaluate(json!({"source":"while (true) {} export default 1;"})).is_err());
    }

    #[test]
    fn a_mistyped_signal_or_reply_does_not_poison_future_checkpoints() {
        let source = r#"export default T3.workflow("sample",{version:1},Effect.fn(function*(){
        yield* T3.wait("ready",{channel:"build",returns:Schema.Boolean});
        const answer=yield* T3.agent("answer",{brief:"Summarize",returns:Schema.Number});
        return answer.value;
    }));"#;
        let run = |history: Value| evaluate(json!({"source":source,"history":history})).unwrap();
        let wrong = run(json!({"ready":"yes"}));
        assert!(wrong["invalidSignal"].is_string());
        assert_eq!(wrong["wait"]["channel"], "build");
        assert_eq!(wrong["history"], json!({}));
        let wrong = run(json!({"ready":true,"answer":{"value":"seven"}}));
        assert!(wrong["invalidAgent"].is_string());
        assert_eq!(wrong["history"], json!({"ready":true}));
        assert!(run(wrong["history"].clone())["agent"].is_object());
        assert_eq!(run(json!({"ready":true,"answer":{"value":7}}))["result"], 7);
    }

    #[test]
    fn a_question_carries_its_timeout_and_the_label_of_its_kind() {
        let ask = |options: &str| {
            evaluate(json!({"source":format!(r#"export default T3.workflow("gate",{{version:1,asks:{{ship:"Release"}}}},Effect.fn(function*(){{
                const answer=yield* T3.ask("ok",{{title:"Go?",choices:["Go"],{options}}});
                return Option.isNone(answer);
            }}));"#)}))
        };
        for (timeout, expected) in [
            ("\"2 days\"", json!(172_800_000)),
            ("\"1.5 seconds\"", json!(1500)),
            ("250", json!(250)),
            ("Duration.minutes(5)", json!(300_000)),
            ("\"Infinity\"", Value::Null),
            ("undefined", Value::Null),
        ] {
            assert_eq!(ask(&format!("timeout:{timeout}")).unwrap()["question"]["timeoutMs"], expected, "{timeout}");
        }
        for timeout in ["\"soon\"", "\"5 fortnights\"", "-1", "NaN", "{}"] {
            let error = ask(&format!("timeout:{timeout}")).unwrap_err();
            assert!(error.contains("as a duration"), "{timeout}: {error}");
        }
        assert_eq!(ask("kind:\"ship\"").unwrap()["question"]["kindLabel"], "Release");
        assert_eq!(ask("kind:\"other\"").unwrap()["question"]["kindLabel"], "Other");
    }

    #[test]
    fn a_step_retries_at_once_or_on_its_schedule_then_fails() {
        let run = |retry: &str, body: &str, request: Value| {
            let source = format!(
                r#"let calls=0;export default T3.workflow("retry",{{version:1}},Effect.fn(function*(){{
                const value=yield* T3.step("work",{{returns:Schema.Number,retry:{retry}}},Effect.sync(()=>{{calls+=1;{body}}}));
                return [value,calls];
            }}));"#
            );
            let mut request = request;
            request["source"] = json!(source);
            evaluate(request)
        };
        let third = "if(calls<3)throw new Error('not yet '+calls);return calls;";
        assert_eq!(run("{times:2}", third, json!({})).unwrap()["result"], json!([3, 3]));
        let failed = run("{times:1}", third, json!({})).unwrap();
        assert!(failed["failure"].as_str().unwrap().contains("not yet 2"));
        assert!(failed["retry"].is_null() && failed["history"]["work"].is_null());
        // A schedule leaves the waiting to the engine: one try per pass, counted in what it hands back.
        let schedule = "{times:2,schedule:Schedule.exponential('2 seconds')}";
        let first = run(schedule, "throw new Error('down')", json!({})).unwrap();
        assert_eq!(first["retry"], json!({"tries":{"work":1},"afterMs":2000}));
        let second = run(schedule, "throw new Error('down')", json!({"tries":first["retry"]["tries"]})).unwrap();
        assert_eq!(second["retry"], json!({"tries":{"work":2},"afterMs":4000}));
        let last = run(schedule, "throw new Error('down')", json!({"tries":second["retry"]["tries"]})).unwrap();
        assert!(last["failure"].as_str().unwrap().contains("down") && last["retry"].is_null());
        assert_eq!(run(schedule, "return 7", json!({"tries":{"work":2}})).unwrap()["result"][0], 7);
        assert_eq!(run("{times:1,schedule:Schedule.spaced('1 minute')}", "throw 1", json!({})).unwrap()["retry"]["afterMs"], 60_000);
        // A value of the wrong shape is the author's mistake, and trying again would not mend it.
        let wrong = run("{times:3}", "return 'text'", json!({})).unwrap();
        assert!(wrong["failure"].as_str().unwrap().contains("Invalid workflow data") && wrong["retry"].is_null());
        for retry in ["{times:-1}", "{times:1.5}", "{}", "{times:1,delay:5}", "{times:1,schedule:5}", "3"] {
            assert!(run(retry, "return 1", json!({})).unwrap_err().contains("step(\"work\")'s retry"), "{retry}");
        }
    }

    fn flow(options: &str, body: &str, request: Value) -> Result<Value, String> {
        let mut request = request;
        request["source"] = json!(format!(r#"export default T3.workflow("flow",{{version:1{options}}},Effect.fn(function*(){{{body}}}));"#));
        evaluate(request)
    }

    #[test]
    fn a_failure_is_data_for_try_and_a_time_that_is_up_is_none() {
        let tried = flow("", r#"return yield* T3.step.try("a",{returns:Schema.Int},Effect.fail("down"));"#, json!({})).unwrap();
        assert_eq!(tried["result"], json!({"outcome":"failed","reason":"down"}));
        assert_eq!(flow("", r#"return yield* T3.step.try("a",{returns:Schema.Int},Effect.succeed(1));"#, json!({})).unwrap()["result"], json!({"outcome":"done","value":1}));

        let agent = r#"const one=yield* T3.agent.try("fix",{brief:"x",returns:Schema.Int,timeout:"1 minute"});
            if(one.outcome==="done")return one.value;
            return yield* T3.agent("again",{brief:one.reason});"#;
        let asked = flow("", agent, json!({})).unwrap();
        assert_eq!((&asked["agent"]["attempt"], &asked["agent"]["timeoutMs"], &asked["agent"]["fresh"]), (&json!(true), &json!(60_000), &json!(false)));
        assert_eq!(flow("", agent, json!({"history":{"fix":{"value":3,"thread":"s1"}}})).unwrap()["result"], 3);
        let next = flow("", agent, json!({"history":{"fix":{"failed":"late","thread":"s1"}}})).unwrap();
        assert_eq!((&next["agent"]["brief"], &next["agent"]["fresh"]), (&json!("late"), &json!(true)));
        assert_eq!(flow("", agent, json!({"history":{"fix":{"value":"three"}}})).unwrap()["name"], "again");

        let wait = r#"yield* T3.sleep("nap","2 days");return Option.isNone(yield* T3.wait("go",{returns:Schema.Null,timeout:"1 hour"}));"#;
        assert_eq!(flow("", wait, json!({})).unwrap()["wait"], json!({"sleep":true,"timeoutMs":172_800_000}));
        assert_eq!(flow("", wait, json!({"history":{"nap":{"@expired":true}}})).unwrap()["wait"]["timeoutMs"], 3_600_000);
        assert_eq!(flow("", wait, json!({"history":{"nap":{"@expired":true},"go":{"@expired":true}}})).unwrap()["result"], true);
        assert_eq!(flow("", wait, json!({"history":{"nap":{"@expired":true},"go":null}})).unwrap()["result"], false);
        assert_eq!(flow("", r#"return yield* T3.skip("old");"#, json!({})).unwrap()["skipped"], "old");
    }

    #[test]
    fn a_step_saves_its_store_writes_with_its_result_or_not_at_all() {
        let body = |end: &str| {
            format!(
                r#"const count=T3.store.entry("count",Schema.Int);const old=T3.store.entry("old",Schema.Int);
                return yield* T3.step("add",{{}},Effect.gen(function*(){{
                    yield* count.update(now=>Option.isNone(now)?1:now.value+1);yield* old.delete;
                    const seen=yield* count.get;{end}
                    return [seen.value,Option.isNone(yield* old.get)];
                }}));"#
            )
        };
        let saved = flow("", &body(""), json!({"store":{"count":4,"old":1}})).unwrap();
        assert_eq!((&saved["result"], &saved["store"]), (&json!([5, true]), &json!({"count":{"value":5},"old":null})));
        let failed = flow("", &body("yield* Effect.fail('no');"), json!({"store":{"count":4}})).unwrap();
        assert!(failed["failure"].is_string());
        assert_eq!(failed["store"], json!({}));
    }

    #[test]
    fn a_step_goes_on_after_each_answer_of_the_engine_and_repeats_only_what_failed() {
        let body = r#"return yield* T3.step("fan",{retry:{times:1}},Effect.gen(function*(){
            const one=yield* T3.start("other",{n:1},{key:"k1"});
            const two=yield* T3.signal({workflow:"other",channel:"go"},one.runId);
            return [one.runId,two];
        }));"#;
        let first = flow("", body, json!({})).unwrap();
        assert_eq!((&first["name"], &first["call"]), (&json!("fan@call:0"), &json!({"op":"start","workflow":"other","input":{"n":1},"key":"k1"})));
        let mut history = json!({"fan@call:0":{"ok":{"runId":"r2"}}});
        let second = flow("", body, json!({"history":history})).unwrap();
        assert_eq!((&second["name"], &second["call"]["value"]), (&json!("fan@call:1"), &json!("r2")));
        history["fan@call:1"] = json!({"failed":"offline"});
        // The one try it has left asks for the failed call again, and counts itself.
        let again = flow("", body, json!({"history":history})).unwrap();
        assert_eq!((&again["name"], &again["retry"]["tries"]["fan"]), (&json!("fan@call:1"), &json!(1)));
        let last = flow("", body, json!({"history":history,"tries":{"fan":1}})).unwrap();
        assert!(last["failure"].as_str().unwrap().contains("offline"));
        assert_eq!(last["history"], json!({"fan@call:0":{"ok":{"runId":"r2"}}}));
        history["fan@call:1"] = json!({"ok":"buffered"});
        let done = flow("", body, json!({"history":history})).unwrap();
        assert_eq!((&done["result"], &done["history"]), (&json!(["r2", "buffered"]), &json!({"fan":["r2","buffered"]})));
    }

    #[test]
    fn a_merge_names_the_commit_that_was_read() {
        let body = r#"return yield* T3.step("merge",{returns:Schema.Unknown},T3.pullRequests.act({project:"/demo",url:"https://example.test/a/b/pull/7"},"merge",{mergeMethod:"squash"}));"#;
        assert_eq!(flow("", body, json!({})).unwrap()["call"]["tool"], "pull_request_read");
        let merge = flow("", body, json!({"history":{"merge@call:0":{"ok":{"headSha":"abc"}}}})).unwrap();
        assert_eq!(merge["call"], json!({"op":"tracker","project":"/demo","tool":"pull_request_merge","input":{"url":"https://example.test/a/b/pull/7","expectedHeadSha":"abc","method":"squash"}}));
    }

    #[test]
    fn on_end_runs_once_for_every_way_a_run_ends() {
        let options = r#",onEnd:(_,end)=>T3.store.entry("end",Schema.Unknown).set([end.id,end.outcome,end.reason??null])"#;
        for (body, cancelled, outcome) in [
            ("return 1;", Value::Null, json!(["r1", "completed", null])),
            (r#"yield* T3.stop("enough");"#, Value::Null, json!(["r1", "stopped", "enough"])),
            (r#"yield* T3.skip("old");"#, Value::Null, json!(["r1", "skipped", "old"])),
            (r#"yield* T3.agent("never",{brief:"x"});"#, json!("user"), json!(["r1", "cancelled", "user"])),
        ] {
            let ended = flow(options, body, json!({"runId":"r1","cancelled":cancelled})).unwrap();
            assert_eq!(ended["store"]["end"]["value"], outcome);
            assert!(ended["agent"].is_null());
            let again = flow(options, body, json!({"runId":"r1","cancelled":cancelled,"history":ended["history"]})).unwrap();
            assert_eq!(again["store"], json!({}), "{outcome}");
        }
        // A run that waits has not ended.
        assert_eq!(flow(options, r#"yield* T3.agent("work",{brief:"x"});"#, json!({})).unwrap()["store"], json!({}));
        assert_eq!(flow(",resumeAfter:['1 minute']", "return 1;", json!({})).unwrap()["resumeAfter"], json!([60_000]));
    }

    #[test]
    fn what_the_runtime_lacks_is_refused_by_name() {
        let refused = |options: &str, body: &str, names: &str| {
            let source = format!(r#"export default T3.workflow("strict",{{version:1{options}}},Effect.fn(function*(){{{body}}}));"#);
            let state = evaluate(json!({"source":source}));
            let said = match &state {
                Ok(state) => state["failure"].as_str().unwrap_or_default().to_string(),
                Err(error) => error.clone(),
            };
            assert!(said.contains(names), "{options} {body}: {state:?}");
        };
        refused("", "const { exec } = T3;", "T3.exec is not available");
        refused("", r#"yield* T3.step("a",{returns:Schema.Date},Effect.succeed("x"))"#, "Schema.Date is not available");
        refused("", r#"yield* T3.step("onEnd",{},Effect.succeed("x"))"#, "reserved");
        refused("", r#"yield* T3.start("other",1,{key:"k"})"#, "belongs inside a step");
        refused("", r#"yield* T3.store.entry("k",Schema.Int).set(1)"#, "belongs inside a step");
        refused("", r#"yield* T3.sleep("a","Infinity")"#, "needs an end");
        refused("", r#"yield* T3.step("a",{return:Schema.String},Effect.succeed("x"))"#, "does not support return");
        refused("", r#"yield* T3.ask("a",{title:"x",choices:["y"],expires:"1 day"})"#, "does not support expires");
        refused("", r#"yield* T3.ask("a",{title:"x",choices:[{value:"y",label:"z"}]})"#, "does not support label");
        refused("", r#"yield* T3.wait("a",{returns:Schema.String,until:"1 day"})"#, "does not support until");
        refused("", r#"yield* T3.agent("a",{brief:"x",issue:"y"})"#, "does not support issue");
        refused("", r#"yield* T3.within("p",{limit:1,size:2},Effect.succeed(1))"#, "does not support size");
        refused(",onEnd:5", "", "onEnd is a function");
        refused(",resumeAfter:['soon']", "", "as a duration");
        refused(",triggers:[T3.daily('09:00',{days:[1]})]", "", "does not support days");
        refused(",triggers:[T3.webhook('x',{secret:'y'})]", "", "does not support secret");
    }

    #[test]
    fn release_from_workflows_guide_and_opened_triggers() {
        let source = r#"const { workflow, step, ask, stop, title } = T3;

export default workflow(
  "release",
  { version: 1, payload: Schema.Struct({ name: Schema.String }) },
  Effect.fn(function* (payload) {
    yield* title(`Release ${payload.name}`);
    const notes = yield* step("notes", { returns: Schema.String }, Effect.succeed("3 fixes"));
    const answer = yield* ask("ship", {
      title: `Ship ${payload.name}? ${notes}`,
      choices: ["Ship", "Hold"],
    });
    if (Option.isNone(answer) || answer.value.choice !== "Ship") return yield* stop("held back");
    return { shipped: payload.name };
  }),
);
"#;
        let release = |history| evaluate(json!({"source":source,"history":history,"payload":{"name":"v1"}})).unwrap();
        let start = release(json!({}));
        assert_eq!(start["question"]["title"], "Ship v1? 3 fixes");
        assert_eq!(release(json!({"ship":{"choice":"Ship"}}))["result"]["shipped"], "v1");
        assert_eq!(release(json!({"ship":null}))["stopped"], "held back");
        let source = r#"const {workflow,Issue,issues,pullRequests,title,subject,tags,agent,within}=T3;
        export default workflow("triage",{version:1,payload:Issue,triggers:[issues.opened({project:"/demo",labels:["bug"]}),pullRequests.opened({project:"/demo",query:"draft:false"})]},
        Effect.fn(function*(issue){
          yield* title(issue.displayKey+" "+issue.title);
          yield* subject(issue);
          yield* tags(issue.labels);
          return yield* within("builders",{limit:1},agent("review",{brief:"Review "+issue.url}));
        }));"#;
        let result = evaluate(json!({"source":source,"payload":{"title":"First","projectId":"/demo","url":"https://example.test/1","labels":["bug"],"displayKey":"#1"}})).unwrap();
        assert_eq!(result["triggers"][0]["labels"], json!(["bug"]));
        assert_eq!(result["triggers"][1]["query"], "draft:false");
        assert_eq!(result["title"], "#1 First");
        assert_eq!(result["subject"]["projectId"], "/demo");
        assert_eq!(result["tags"], json!(["bug"]));
        assert_eq!(result["pools"]["builders"], 1);
        assert_eq!(result["agent"]["brief"], "Review https://example.test/1");
        assert!(evaluate(json!({"source":source.replace("issues.opened","pullRequests.opened"),"inspect":true})).is_err());
        let tick = r#"export default T3.workflow("clock",{version:1,payload:T3.Tick},Effect.fn(function*(tick){return tick.scheduledAt}));"#;
        assert_eq!(evaluate(json!({"source":tick,"scheduled":true,"payload":{"scheduledAt":1000}})).unwrap()["result"], "1970-01-01T00:00:01.000Z");
    }

    #[test]
    fn one_bare_workflow_can_use_the_run_id_and_tracker_entry() {
        let source = r#"const {workflow,issues,Issue,subject,tags}=T3;
        workflow("dependencies",{version:1,payload:Issue,returns:Schema.String,triggers:[issues.opened({project:"/demo"})]},
          Effect.fn(function*(item,run){
            yield* subject(item);
            yield* tags(item.labels.map(label=>label.name));
            return run.id + "/" + item.author.login + "/" + item.host;
          }));"#;
        let run = |source: &str, url: &str| {
            evaluate(json!({"source":source,"opened":true,"runId":"r1","payload":{"title":"First","projectId":"/demo","url":url,"host":"github","author":"sample","labels":["bug"],"number":7}}))
        };
        let issue = "https://example.test/team/repo/issues/7";
        let result = run(source, issue).unwrap();
        assert_eq!(result["subject"]["state"]["category"], "open");
        assert_eq!(result["subject"]["scope"], "team/repo");
        assert_eq!(result["subject"]["key"], "7");
        assert_eq!(result["result"], "r1/sample/example.test");
        assert_eq!(result["tags"], json!(["bug"]));
        let pr = run(&source.replace("payload:Issue", "payload:T3.PullRequest"), "https://example.test/team/repo/-/merge_requests/7").unwrap();
        assert_eq!(pr["subject"]["repository"], "team/repo");
        assert!(run(&source.replace("returns:Schema.String", "returns:Schema.Boolean"), issue).is_err());
        assert!(run(&format!("{source}\nT3.workflow('other',{{version:1}},()=>{{}});"), issue).is_err());
        assert!(evaluate(json!({"source":"const nothing=1;","inspect":true})).is_err());
    }

    #[test]
    fn dependency_report_only_runs_in_the_selected_project_and_thread() {
        let source = r#"const { workflow, agent, ask, stop, title, every, Tick } = T3;

workflow(
  "dependency-report",
  { version: 1, payload: Tick, triggers: [every("1 day")] },
  Effect.fn(function* (tick) {
    yield* title(`Dependencies ${tick.scheduledAt.slice(0, 10)}`);

    const audit = yield* agent("audit", {
      project: "/home/me/app", // the project's folder, or its id
      brief: "List this repository's outdated dependencies. Do not change any file.",
      returns: Schema.Struct({
        outdated: Schema.Array(Schema.Struct({ name: Schema.String, latest: Schema.String })),
      }),
    });
    if (audit.value.outdated.length === 0) return yield* stop("nothing is outdated");

    const answer = yield* ask("approve-upgrade", {
      title: `Upgrade ${audit.value.outdated.length} dependencies?`,
      choices: ["upgrade", "skip"],
      data: audit.value,
      timeout: "2 days",
    });
    if (Option.isNone(answer) || answer.value.choice === "skip") {
      return yield* stop("not approved");
    }

    yield* agent("upgrade", {
      thread: audit.thread,
      brief: "Upgrade the dependencies you listed, run the tests, and say what changed.",
    });
  }),
);
"#;
        let run = |source: &str, project: &str, history: Value| evaluate(json!({"source":source,"payload":{"scheduledAt":"2026-01-02T00:00:00Z"},"project":project,"history":history}));
        let project = "/home/me/app";
        let initial = run(source, project, json!({})).unwrap();
        assert_eq!(initial["title"], "Dependencies 2026-01-02");
        assert_eq!(initial["name"], "audit");
        let mut history = json!({"audit":{"thread":"s1","value":{"outdated":[{"name":"demo","latest":"1"}]}}});
        assert_eq!(run(source, project, history.clone()).unwrap()["question"]["title"], "Upgrade 1 dependencies?");
        history["approve-upgrade"] = json!({"choice":"upgrade"});
        assert_eq!(run(source, project, history.clone()).unwrap()["name"], "upgrade");
        assert!(run(&source.replace("thread: audit.thread", "thread: {threadId:'other'}"), project, history).is_err());
        assert!(run(source, "/other", json!({})).is_err());
        for option in ["environment", "model", "runtimeMode", "interactionMode", "workspace", "quiet"] {
            let modified = source.replace("project:", &format!("{option}:'other', project:"));
            assert!(run(&modified, project, json!({})).is_err(), "{option}");
        }
    }
}
