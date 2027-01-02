"""Copilot's headless server as the tests need it: it answers every call, and a prompt says what its turn does."""
import json, os, sys, time

out, options = sys.stdout.buffer, json.loads(os.environ.get("FAKE", "{}"))
log = open(os.environ["FAKE_LOG"], "a")
session, mode, permissions, serial = "", "interactive", "manual", 0
busy, flow, asked = options.get("busy", 0), list(options.get("flow", [])), None
held, paths = None, []
turns = ["one", "one/steer/1", "two", "three"]
history = [{"id": f"event-{turn}", "type": "user.message", "data": {"clientTurnId": turn, "content": turn}} for turn in turns]


def write(message):
    body = json.dumps({"jsonrpc": "2.0", **message}).encode()
    out.write(b"Content-Length: %d\r\n\r\n" % len(body) + body)
    out.flush()


def read():
    length = None
    while line := sys.stdin.buffer.readline():
        if line.strip():
            length = int(line.split(b":")[1])
        elif length:
            return json.loads(sys.stdin.buffer.read(length))
    sys.exit()


def event(kind, data, **more):
    global serial
    serial += 1
    write({"method": "session.event", "params": {"sessionId": session, "event": {"id": f"e{serial}", "type": kind, "data": data, **more}}})


def say(text, id="m"):
    for part in (text[:2], text[2:]):
        event("assistant.message_delta", {"messageId": id, "deltaContent": part})
    event("assistant.message", {"messageId": id, "content": text})


def idle(**data):
    event("assistant.idle", data)


def permission(id, prompt, request, **more):
    event("permission.requested", {"requestId": id, "promptRequest": prompt, "permissionRequest": request, "approvalPolicy": {"hostAutoApprovalAllowed": True}, **more})


def turn(prompt, id):
    global asked
    word = prompt.split()[0]
    if word == "blocked":
        return event("session.warning", {"warningType": "policy_blocked", "message": "Not allowed"})
    event("user.message", {"clientTurnId": id, "content": prompt})
    if word == "hello":
        event("assistant.message_delta", {"messageId": "draft", "deltaContent": "no", "fusion": {"commitId": None}}, ephemeral=True)
        event("assistant.reasoning", {"reasoningId": "r", "content": "Hm."})
        say("Hi.", "a")
        say("There.", "b")
        event("tool.execution_start", {"toolCallId": "t", "toolName": "bash", "arguments": {"command": "ls"}})
        event("tool.execution_complete", {"toolCallId": "t", "success": True, "result": {"content": "x"}, "shellExecution": {"exitCode": 0}})
        event("assistant.usage", {"inputTokens": 100, "cacheReadTokens": 60, "cacheWriteTokens": 10, "outputTokens": 5})
        event("session.usage_info", {"currentTokens": 105, "tokenLimit": 1000})
        idle()
    elif word == "path":
        asked = [{"kind": "commands", "fullCommandText": "cat /x"}, {"toolCallId": "c", "command": "cat /x"}]
        permission("p1", {"kind": "path", "paths": ["/x"], "accessKind": "shell"}, asked[1])
    elif word == "paths":
        for call in ("a", "b"):
            permission(f"path-{call}", {"kind": "path", "paths": ["/x"], "accessKind": "shell"}, {"toolCallId": call, "command": call})
    elif word in ("wake", "wakes"):
        say("Done.")
        idle()
        say("Woke.", "w")
        event("assistant.usage", {"inputTokens": 7, "outputTokens": 1})
        if word == "wake":
            idle()
    elif word == "asks-later":
        say("Done.")
        idle()
        permission("later", {"kind": "commands", "fullCommandText": "rm x"}, {"toolCallId": "l"}, agentId="w")
    elif word == "asks-before":
        permission("later", {"kind": "commands", "fullCommandText": "rm x"}, {"toolCallId": "l"}, agentId="w")
        say("Done.")
        idle()
    elif word == "read":
        asked = [{"kind": "read", "path": "/etc/hosts"}, {"toolCallId": "r2"}]
        permission("p1", {"kind": "read", "path": prompt.split()[-1]}, {"toolCallId": "r1"})
    elif word == "plan":
        write({"id": 900, "method": "exitPlanMode.request", "params": {"sessionId": session, "summary": "Do it", "actions": ["autopilot", "interactive"], "recommendedAction": "autopilot"}})
    elif word == "question":
        write({"id": 901, "method": "userInput.request", "params": {"sessionId": session, "question": "Which?", "choices": ["a", "b"]}})
    elif word == "agents":
        event("tool.execution_start", {"toolCallId": "task", "toolName": "task", "arguments": {"description": "Look", "mode": "background"}})
        event("subagent.started", {"toolCallId": "task", "agentName": "explore", "agentDisplayName": "Explore", "executionMode": "background"}, agentId="w")
        event("tool.execution_start", {"toolCallId": "inner", "toolName": "view", "arguments": {"path": "a.rs"}}, agentId="w")
        event("assistant.message", {"messageId": "x", "content": "Found it"}, agentId="w")
        event("session.background_tasks_changed", {})
        event("subagent.completed", {}, agentId="w")
        idle()
    elif word == "recover":
        event("session.error", {"errorType": "query", "message": "Try again"})
        say("Fine.")
        idle()
    elif word == "fail":
        event("session.error", {"errorType": "quota", "message": "No allowance left", "url": "https://github.com/upgrade"})
    elif word == "signed-out":
        event("session.error", {"errorType": "authentication", "errorCode": "no_account", "message": "x"})
    elif word == "full":
        event("session.error", {"errorType": "context_limit", "message": "Too long"})
        idle()
    elif word == "todos":
        event("session.todos_changed", {})
    elif word != "wait":
        say(f"read: {prompt}")
        idle()


def decided(method, params, result):
    """What follows once the thread answered."""
    global asked, mode
    if method == "session.permissions.handlePendingPermissionRequest":
        if params["requestId"] == "p1" and asked:
            permission("p2", *asked)
            asked = None
        elif params["requestId"].startswith("path-"):
            paths.append(params["requestId"][-1])
            for call in ("a", "b") if len(paths) == 2 else ():
                permission(f"run-{call}", {"kind": "commands", "fullCommandText": call}, {"toolCallId": call, "command": call})
        elif params["requestId"] not in ("later", "run-a"):
            idle()
    elif method is None and result and "approved" in result:
        mode = "interactive" if result["approved"] else mode
        event("session.mode_changed", {"newMode": mode})
        idle()
    elif method is None:
        say(json.dumps(result.get("answer")))
        idle()


ANSWERS = {
    "connect": lambda p: {"protocolVersion": options.get("protocol", 4)},
    "ping": lambda p: {"protocolVersion": 4},
    "status.get": lambda p: {"version": "1.2.3"},
    "user.settings.get": lambda p: {"settings": options.get("settings", {})},
    "auth.getStatus": lambda p: options.get("auth", {"isAuthenticated": True, "login": "octo", "authType": "user"}),
    "account.getCurrentAuth": lambda p: {"authInfo": {"copilotUser": {"copilot_plan": "individual", **options.get("user", {})}}},
    "account.getQuota": lambda p: {"quotaSnapshots": {"premium_interactions": {"entitlementRequests": 300, "remainingPercentage": 75, "resetDate": "2999-01-01"}}},
    "agents.discover": lambda p: {"agents": [{"id": "reviewer", "displayName": "Reviewer", "source": "project", "mcpServers": {"theirs": {}}}]},
    "session.agent.list": lambda p: {"agents": [{"id": "reviewer", "source": "project", "mcpServers": {"theirs": {}}}]},
    "session.agent.reload": lambda p: {"agents": []},
    "models.list": lambda p: {"models": options.get("models", [{"id": "auto", "name": "Auto"}, {"id": "gpt", "name": "GPT", "supportedReasoningEfforts": ["low", "high"], "defaultReasoningEffort": "high"}])},
    "mcp.discover": lambda p: {"servers": [{"name": "mine"}]},
    "session.model.getCurrent": lambda p: {"modelId": "gpt", "reasoningEffort": "low", "contextTier": "default"},
    "session.model.switchTo": lambda p: {"status": "applied"},
    "session.agent.getCurrent": lambda p: {"agent": None},
    "session.mode.get": lambda p: mode,
    "session.permissions.folderTrust.isTrusted": lambda p: {"trusted": options.get("trusted", False)},
    "session.metadata.getWorkingDirectoryContext": lambda p: {"gitRoot": None},
    "session.permissions.configure": lambda p: {"success": True},
    "session.history.compact": lambda p: {"success": options.get("compacts", True)},
    "session.getMessages": lambda p: {"events": history},
    "sessions.fork": lambda p: {"sessionId": "copy"},
    "session.tasks.list": lambda p: {"tasks": [{"id": "w", "type": "agent", "status": "running", "executionMode": "background"}, {"id": "s", "type": "shell", "status": "running", "executionMode": "sync"}]},
    "session.plan.readSqlTodos": lambda p: {"rows": [{"title": "First", "status": "done"}, {"description": "Second", "status": "in_progress"}]},
    "session.commands.list": lambda p: {"commands": [{"kind": "builtin", "name": "review"}, {"kind": "builtin", "name": "quit"}, {"kind": "skill", "name": "ship", "description": "Ship it"}]},
    "session.commands.invoke": lambda p: {"kind": "agent-prompt", "prompt": f"expanded {p['name']}: {p['input']}"} if p["input"] else {"kind": "text", "text": "Name a topic."},
    "account.authenticate.begin": lambda p: {"flowId": "flow"},
    "account.authenticate.advance": lambda p: flow.pop(0) if flow else None,
}

while True:
    message = read()
    method, params = message.get("method"), message.get("params") or {}
    log.write(json.dumps(message) + "\n")
    log.flush()
    if method is None:
        decided(None, {}, message.get("result"))
        continue
    failure = options.get("fails", {}).get(method)
    result = ANSWERS.get(method, lambda p: {})(params)
    if method in ("session.create", "session.resume"):
        session = params["sessionId"]
    elif method == "sessions.checkInUse":
        result, busy = {"inUse": params["sessionIds"] if busy > 0 else []}, busy - 1
    elif method == "session.permissions.setMode":
        permissions = "manual" if params["mode"] in options.get("forbids", []) else params["mode"]
        result = {"mode": permissions}
    elif method == "session.mode.set":
        mode = params["mode"]
        event("session.mode_changed", {"newMode": mode})
    elif method == "session.send":
        result = {"messageId": f"sent-{params['clientTurnId']}"}
    if failure:
        write({"id": message["id"], "error": {"code": -32603, "message": failure}})
        continue
    if result is None:
        continue
    write({"id": message["id"], "result": result})
    if method == "session.send":
        if "/steer/" in params["clientTurnId"]:
            if params["prompt"] == "held":
                held = params["clientTurnId"]
                continue
            if params["prompt"] != "late":
                event("user.message", {"clientTurnId": params["clientTurnId"], "content": params["prompt"]})
                say(f"steered: {params['prompt']}")
            idle()
        else:
            turn(params["prompt"], params["clientTurnId"])
    elif method == "session.abort":
        idle(aborted=True)
        if held:
            # Copilot takes up the message of the stopped turn as a prompt, a moment after the stop.
            time.sleep(0.2)
            event("user.message", {"clientTurnId": held, "content": "held"})
            say("Work nobody wants.")
            held = None
    elif method == "session.plan.readSqlTodos":
        idle()
    elif method == "session.history.compact" and options.get("compacts", True):
        event("session.compaction_start", {})
        event("session.compaction_complete", {"success": True})
    elif method == "session.permissions.handlePendingPermissionRequest":
        decided(method, params, None)
