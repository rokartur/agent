// The pairing page of client access, served when this build of Agent carries no mobile client. It trades the code
// from the pairing link for a cookie this script never sees, and keeps nothing itself.
(function () {
  "use strict";

  var API = "/client/v1";
  var byId = function (id) {
    return document.getElementById(id);
  };
  var checking = byId("checking");
  var form = byId("pairing");
  var paired = byId("paired");
  var code = byId("code");
  var name = byId("name");
  var problem = byId("problem");
  var button = byId("pair");
  var signOutProblem = byId("sign-out-problem");

  // The code arrives in the link's fragment, which no server and no proxy sees. It leaves the address bar at once,
  // so it is not in the history, a bookmark or a shared screenshot of the address.
  function codeOfLink() {
    var found = /(?:^|[#&])token=([^&]+)/.exec(location.hash);
    if (!found) return "";
    history.replaceState(null, "", location.pathname + location.search);
    try {
      return decodeURIComponent(found[1]);
    } catch (error) {
      return "";
    }
  }

  // What the device calls itself in the computer's list: its kind and browser, nothing personal.
  function deviceName() {
    var agent = navigator.userAgent || "";
    var device = /iPhone/.test(agent)
      ? "iPhone"
      : /iPad/.test(agent)
        ? "iPad"
        : /Android/.test(agent)
          ? "Android"
          : /Macintosh/.test(agent)
            ? "Mac"
            : /Windows/.test(agent)
              ? "Windows PC"
              : /Linux/.test(agent)
                ? "Linux"
                : "Device";
    var browser = /Edg\//.test(agent)
      ? "Edge"
      : /Firefox\/|FxiOS\//.test(agent)
        ? "Firefox"
        : /Chrome\/|CriOS\//.test(agent)
          ? "Chrome"
          : /Safari\//.test(agent)
            ? "Safari"
            : "";
    return browser ? device + " · " + browser : device;
  }

  function show(section) {
    checking.hidden = section !== checking;
    form.hidden = section !== form;
    paired.hidden = section !== paired;
  }

  function say(element, text) {
    element.textContent = text;
    element.hidden = !text;
  }

  // An answer of the API: `{"result": …}`, or `{"error": {"code", "message"}}` with the status that says why.
  function send(method, path, body) {
    var init = { method: method, credentials: "same-origin", cache: "no-store", headers: {} };
    if (method !== "GET") {
      init.headers["X-Agent-Client"] = "1";
      init.headers["Content-Type"] = "application/json";
      init.body = JSON.stringify(body || {});
    }
    return fetch(API + path, init).then(function (response) {
      return response
        .text()
        .then(function (text) {
          try {
            return text ? JSON.parse(text) : {};
          } catch (error) {
            return {};
          }
        })
        .then(function (answer) {
          if (response.ok && !answer.error) return answer.result === undefined ? null : answer.result;
          var failure = new Error((answer.error && answer.error.message) || "The computer could not do this (" + response.status + ").");
          failure.status = response.status;
          failure.code = (answer.error && answer.error.code) || "";
          throw failure;
        });
    });
  }

  var SCOPES = {
    "orchestration:read": "View threads",
    "orchestration:operate": "Send prompts and operate threads",
    "source-control:write": "Change pull requests and issues",
    "diagnostics:read": "View usage",
    "filesystem:read": "List files and read changes",
  };

  function showPaired(me) {
    byId("title").textContent = "This device is paired";
    say(byId("summary"), "This device can reach Agent on " + me.host.name + ".");
    byId("computer").textContent = me.host.name;
    byId("device").textContent = me.client.label;
    byId("permissions").textContent = me.client.scopes
      .map(function (scope) {
        // A device paired when this named files alone has no right to read changes.
        if (scope === "filesystem:read" && me.methods.indexOf("review_snapshot") < 0) return "List files";
        return SCOPES[scope] || scope;
      })
      .join(", ");
    byId("expiry").textContent = "Until " + new Date(me.client.expires).toLocaleDateString() + ", and 30 days past each use";
    show(paired);
  }

  function showForm(text) {
    byId("title").textContent = "Pair with Agent";
    say(problem, text || "");
    show(form);
    (code.value ? name : code).focus();
  }

  form.addEventListener("submit", function (event) {
    event.preventDefault();
    var typed = code.value.trim();
    if (!typed) {
      say(problem, "Enter the code Agent shows on your computer.");
      code.focus();
      return;
    }
    button.disabled = true;
    say(problem, "");
    send("POST", "/pair", { code: typed, label: name.value.trim() || deviceName() })
      .then(function (me) {
        code.value = "";
        showPaired(me);
      })
      .catch(function (error) {
        say(problem, error.status ? error.message : "This device cannot reach the computer. Check the connection, then try again.");
        if (error.code === "invalid_code") code.select();
      })
      .then(function () {
        button.disabled = false;
      });
  });

  byId("sign-out").addEventListener("click", function () {
    say(signOutProblem, "");
    send("POST", "/unpair", {})
      .then(function () {
        showForm("This device is no longer paired. To pair it again, create a new code in Agent.");
      })
      .catch(function (error) {
        if (error.status === 401) showForm("");
        else say(signOutProblem, error.status ? error.message : "This device cannot reach the computer. It stays paired until it can.");
      });
  });

  code.value = codeOfLink();
  name.value = deviceName();
  send("GET", "/me")
    .then(showPaired)
    .catch(function (error) {
      if (error.status === 401 && (error.code === "revoked" || error.code === "expired")) showForm(error.message);
      else if (error.status === 421 || error.code === "origin") showForm(error.message);
      else showForm("");
    });
})();
