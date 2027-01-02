import { Button } from "@rokartur/ui/button";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@rokartur/ui/menu";
import type { ReactNode } from "react";
import { optionName, splitOptions } from "./approval-options";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";

type Option = { kind: string; id: string; name: string };

/** The answers of an approval as T3 Code sets them: Decline, Approve and, behind the ellipsis, the rest with `extra`. */
export function ApprovalActions({
  options,
  disabled,
  onChoose,
  extra,
}: {
  options: readonly Option[];
  disabled: boolean;
  onChoose: (id: string) => void;
  extra?: ReactNode;
}) {
  const t = useTranslation();
  const { decline, approve, more } = splitOptions(options);
  // With neither, the menu alone would hide that there is something to answer.
  const plain = !decline && !approve;
  const buttons = plain ? more : [decline, approve].filter((option) => option !== undefined);
  return (
    <div className="flex min-w-0 flex-wrap items-center justify-end gap-2">
      {buttons.map((option) => (
        <Button
          key={option.id}
          size="sm"
          data-permission-option={option.id}
          disabled={disabled}
          variant={option === approve ? "primary" : "secondary"}
          className="px-[9px] whitespace-normal"
          onClick={() => onChoose(option.id)}
        >
          {t(optionName(option))}
        </Button>
      ))}
      {((!plain && more.length > 0) || extra) && (
        <Menu>
          <MenuTrigger
            disabled={disabled}
            render={
              <Button
                size="sm"
                variant="secondary"
                className="size-7 px-0"
                data-permission-option=""
                aria-label={t("More approval options")}
                title={t("More approval options")}
              />
            }
          >
            <Icon name="ellipsis" />
          </MenuTrigger>
          <MenuContent side="top" align="end">
            {!plain &&
              more.map((option) => (
                <MenuItem key={option.id} onSelect={() => onChoose(option.id)}>
                  {t(optionName(option))}
                </MenuItem>
              ))}
            {extra}
          </MenuContent>
        </Menu>
      )}
    </div>
  );
}
