import { SecretSource } from "./secret-provider";
import { Button } from "@rokartur/ui/button";
import { Input } from "@rokartur/ui/input";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import { useState } from "react";
import { useTranslation } from "./internationalization";

export function GrokKey({ account, locked }: { account: string; locked: boolean }) {
  const t = useTranslation();
  const client = useQueryClient();
  const queryKey = ["grok-connection", account];
  const [draft, setDraft] = useState("");
  const reference = draft.trim();
  const valid = /^(?:keychain:|op:\/\/)\S/.test(reference) && !/[\r\n]/.test(reference);
  const current = useQuery({ queryKey, queryFn: () => invoke<boolean>("provider_grok_key", { account }) });
  const save = useMutation({
    mutationFn: (value: string) => invoke<boolean>("provider_grok_key", { account, value }),
    onSuccess: (configured) => {
      client.setQueryData(queryKey, configured);
      setDraft("");
      void client.invalidateQueries({ queryKey: ["provider-status", "cursor", account] });
    },
  });
  return (
    <section className="space-y-3 border-t py-3" aria-label={t("Grok Build connection")}>
      <h3 className="text-sm font-medium">
        {t("Connection")} · {account || t("Default")}
      </h3>
      <p className="text-xs text-muted">
        {current.data
          ? t("This account uses CURSOR_API_KEY. Remove the reference to sign in with a browser.")
          : t("Sign in with a browser or save a secret reference for this account.")}{" "}
        {t("Changing credentials stops this account's running threads and keeps their history.")}
      </p>
      <fieldset className="flex flex-col gap-2" disabled={locked || current.data === undefined || save.isPending}>
        <Input
          label={t("{name} reference", { name: "CURSOR_API_KEY" })}
          autoComplete="off"
          maxLength={512}
          placeholder={t("keychain:service or op://vault/item/field")}
          value={draft}
          onChange={(event) => {
            save.reset();
            setDraft(event.target.value);
          }}
        />
        <SecretSource value={draft} set={setDraft} onlyReferences />
        {reference && !valid && <p role="alert">{t("Use a Keychain or 1Password reference. Do not paste a key.")}</p>}
        <div className="flex gap-2">
          <Button disabled={!valid} onClick={() => save.mutate(reference)}>
            {t("Save reference")}
          </Button>
          {current.data && <Button onClick={() => save.mutate("")}>{t("Remove reference")}</Button>}
        </div>
        {!account && (
          <p className="text-xs text-muted">
            {t("The default account also uses CURSOR_API_KEY from Variables. Remove it there to disable fallback.")}
          </p>
        )}
      </fieldset>
      {(save.error || current.error) && (
        <p role="alert" className="text-sm break-words text-danger">
          {String(save.error ?? current.error)}
        </p>
      )}
    </section>
  );
}
