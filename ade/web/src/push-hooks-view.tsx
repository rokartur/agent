import { Fragment } from "react";
import { useTranslation } from "./internationalization";
import type { PushHooksAsked } from "./push-hooks";

/** The branch and the hooks a push would run, which the person approves by name. */
export function PushHooks({ hooks }: { hooks: PushHooksAsked }) {
  const t = useTranslation();
  return (
    <dl data-approval-detail="push-hooks" className="grid min-w-0 grid-cols-[auto_1fr] gap-x-3 gap-y-0.5 text-xs">
      <dt className="text-secondary">{t("Branch")}</dt>
      <dd className="min-w-0 font-mono wrap-anywhere select-text">{hooks.branch}</dd>
      {hooks.files.map((file) => (
        <Fragment key={file}>
          <dt className="text-secondary">{t("Hook file")}</dt>
          <dd className="min-w-0 font-mono wrap-anywhere select-text">{file}</dd>
        </Fragment>
      ))}
      {hooks.commands.map(({ name, command }, ix) => (
        <Fragment key={ix}>
          <dt className="text-secondary">{t("Configured hook")}</dt>
          <dd className="min-w-0 wrap-anywhere select-text">
            <span className="me-2">{name}</span>
            <code className="font-mono">{command}</code>
          </dd>
        </Fragment>
      ))}
    </dl>
  );
}
