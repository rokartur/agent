// The consent page of Agent's MCP sign-in. It shows who asks, takes the owner's pairing code or waits for an approval
// in Agent's own window, and then sends the browser back to the app. Everything it shows from the app is set as text.
(function () {
  "use strict";

  var request = new URLSearchParams(window.location.search).get("request") || "";
  var byId = function (id) {
    return document.getElementById(id);
  };
  var status = byId("status");
  var ask = byId("ask");
  var done = byId("done");
  var form = byId("form");
  var code = byId("code");
  var error = byId("error");
  var approve = byId("approve");
  var deny = byId("deny");
  // The names client access gives its permissions.
  var TITLES = {
    "orchestration:read": "View environment",
    "orchestration:operate": "Operate tasks",
    "diagnostics:read": "View diagnostics and usage",
    "filesystem:read": "Read files"
  };
  var OVER = "This sign-in is over or has expired. Start it again in the app that asked.";
  var POLL_MS = 1500;
  // The approve button works a moment after the details appear: a click meant for something else approves nothing.
  var ARM_MS = 700;
  var shown = false;
  var armed = false;
  var busy = false;
  var over = false;
  var timer = 0;

  function fail(text) {
    error.textContent = text;
    error.hidden = !text;
  }

  function finish(text) {
    over = true;
    window.clearTimeout(timer);
    ask.hidden = true;
    status.hidden = true;
    done.hidden = false;
    byId("result").textContent = text;
  }

  function typed() {
    return code.value.replace(/[\s-]/g, "").toUpperCase();
  }

  function refresh() {
    approve.disabled = busy || !armed || !/^[2-9A-HJ-NP-Z]{12}$/.test(typed());
    deny.disabled = busy;
    code.disabled = busy;
  }

  function call(path, body) {
    var options = { method: "GET", cache: "no-store", credentials: "omit", redirect: "error", referrerPolicy: "no-referrer" };
    if (body) {
      options.method = "POST";
      options.headers = { "Content-Type": "application/json", "X-Agent-Client": "1" };
      options.body = JSON.stringify(body);
    }
    return fetch(path, options).then(function (response) {
      return response
        .json()
        .catch(function () {
          return {};
        })
        .then(function (json) {
          return { status: response.status, json: json || {} };
        });
    });
  }

  function message(answer, fallback) {
    var said = answer.json && answer.json.error && answer.json.error.message;
    return typeof said === "string" && said ? said : fallback;
  }

  // Back to the app, at the address it registered: an https one, or one on this computer.
  function leave(redirect) {
    var target;
    try {
      target = new URL(redirect);
    } catch (problem) {
      target = null;
    }
    if (!target || (target.protocol !== "https:" && target.protocol !== "http:")) {
      finish("This computer answered with an address this page will not open. Start the sign-in again in the app.");
      return;
    }
    finish("Done. Returning to the app. You can close this page if nothing happens.");
    window.location.replace(target.href);
  }

  function decide(decision, extra) {
    if (busy || over) {
      return;
    }
    busy = true;
    fail("");
    refresh();
    var body = { request: request, decision: decision };
    if (extra) {
      body.code = extra;
    }
    call("/oauth/mcp/decision", body)
      .then(function (answer) {
        busy = false;
        var redirect = answer.json && answer.json.result && answer.json.result.redirect;
        if (answer.status === 200 && typeof redirect === "string") {
          leave(redirect);
          return;
        }
        if (answer.status === 404) {
          finish(OVER);
          return;
        }
        // Waiting for the owner, or two decisions at once: the next look settles it.
        if (answer.status !== 409) {
          fail(message(answer, "This computer did not take the decision. Try again."));
        }
        refresh();
      })
      .catch(function () {
        busy = false;
        fail("This computer did not answer. Check that Agent is running, then try again.");
        refresh();
      });
  }

  function show(result) {
    var app = result.app || {};
    byId("app").textContent = String(app.name || "An app");
    byId("redirect").textContent = String(app.redirect || "");
    byId("where").textContent = app.loopback
      ? "An app on the computer this browser runs on."
      : "A website. Check that this is the address of the app you are connecting.";
    var asked = byId("asked");
    asked.textContent = "";
    var names = Array.isArray(result.asked) ? result.asked : [];
    if (!names.length) {
      names = ["orchestration:read"];
    }
    names.forEach(function (name) {
      var item = document.createElement("li");
      item.textContent = TITLES[name] || String(name);
      asked.appendChild(item);
    });
    status.hidden = true;
    ask.hidden = false;
    code.focus();
    window.setTimeout(function () {
      armed = true;
      refresh();
    }, ARM_MS);
  }

  function look() {
    if (over) {
      return;
    }
    call("/oauth/mcp/approval?request=" + encodeURIComponent(request))
      .then(function (answer) {
        if (over) {
          return;
        }
        if (answer.status === 404) {
          finish(OVER);
          return;
        }
        var result = answer.status === 200 && answer.json.result;
        if (result) {
          if (!shown) {
            shown = true;
            show(result);
          }
          // Decided in Agent's own window: this page only carries the answer back to the app.
          if ((result.state === "approved" || result.state === "denied") && !busy) {
            decide("continue");
          }
        } else if (!shown) {
          status.textContent = message(answer, "This computer could not show this sign-in. Nothing was approved.");
        }
        timer = window.setTimeout(look, POLL_MS);
      })
      .catch(function () {
        if (!over) {
          timer = window.setTimeout(look, POLL_MS * 2);
        }
      });
  }

  form.addEventListener("submit", function (event) {
    event.preventDefault();
    if (!approve.disabled) {
      decide("approve", typed());
    }
  });
  deny.addEventListener("click", function () {
    decide("deny");
  });
  code.addEventListener("input", function () {
    fail("");
    refresh();
  });

  if (!request) {
    finish("This page opens from an app that asks to connect to Agent. Nothing was approved.");
  } else {
    look();
  }
})();
