import { Button } from "@rokartur/ui/button";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { githubApp } from "./forge-ipc";
import { useTranslation } from "./internationalization";
import { openLink } from "./ipc";

const loginKey = ["forge-github-app"];

export function GithubAppLogin() {
  const t = useTranslation();
  const client = useQueryClient();
  const status = useQuery({
    queryKey: loginKey,
    queryFn: () => githubApp("status"),
    retry: false,
    refetchInterval: (query) =>
      query.state.status !== "error" && query.state.data?.state === "waiting" ? 5000 : false,
  });
  const signIn = useMutation({
    mutationFn: githubApp,
    onMutate: () => client.cancelQueries({ queryKey: loginKey }),
    onSuccess: (data) => {
      client.setQueryData(loginKey, data);
      void client.invalidateQueries({ queryKey: ["forge-hosts"] });
    },
  });
  const result = status.data;
  const error = signIn.error ?? status.error;
  const [linkError, setLinkError] = useState("");
  if (!result || result.state === "disabled") return null;
  return (
    <div className="flex flex-col items-start gap-1 text-xs">
      {result.state === "waiting" && !error && (
        <>
          <span role="status">{t("Enter this code on GitHub")}</span>
          <button
            type="button"
            title={t("Copy")}
            className="cursor-text rounded-sm bg-selected px-1.5 py-0.5 text-sm select-text"
            onClick={() => {
              setLinkError("");
              void navigator.clipboard.writeText(result.code).catch((reason) => setLinkError(String(reason)));
            }}
          >
            <code className="select-all font-semibold">{result.code}</code>
          </button>
          <Button
            size="sm"
            onClick={() => {
              setLinkError("");
              void openLink("", "https://github.com/login/device").catch((reason) => setLinkError(String(reason)));
            }}
          >
            {t("Open GitHub device sign-in")}
          </Button>
          {linkError && <p role="alert">{linkError}</p>}
        </>
      )}
      {result.state === "active" && <span role="status">{t("Signed in to the GitHub App until you quit Agent.")}</span>}
      <Button
        size="sm"
        variant="ghost"
        disabled={signIn.isPending}
        onClick={() => signIn.mutate(result.state === "off" ? "begin" : "cancel")}
      >
        {result.state === "off"
          ? t("Sign in with GitHub App")
          : result.state === "active"
            ? t("Sign out of GitHub App")
            : t("Cancel sign-in")}
      </Button>
      <span className="text-secondary">{t("Saved credentials and selected gh accounts take priority.")}</span>
      {error && (
        <p role="alert" className="text-danger">
          {String(error)}
        </p>
      )}
    </div>
  );
}
