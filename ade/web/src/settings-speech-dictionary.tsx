// Voice → Your dictionary and Project dictionary: the words dictation spells the user's way. The editor is T3 Code's,
// DictionaryEditor in apps/web/src/components/settings/VoiceSettingsPanel.tsx at
// 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import { Button as SmallButton } from "@rokartur/ui/prompt-input";
import { Button } from "@rokartur/ui/button";
import { Input } from "@rokartur/ui/input";
import { useRef, useState } from "react";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { SettingsRow } from "./settings-layout";
import { addTerms, dictionary, dictionaryKey, parseDictionary, type Term } from "./speech-dictionary";

export function SpeechDictionary({ project }: { project?: string }) {
  const t = useTranslation();
  const [words, setWords] = useState(() => dictionary(project));
  const [draft, setDraft] = useState("");
  const [alias, setAlias] = useState<{ term: string; value: string } | null>(null);
  const [problem, setProblem] = useState("");
  const field = useRef<HTMLTextAreaElement>(null);
  const title = project ? t("Project dictionary") : t("Your dictionary");
  const save = (next: Term[]) => {
    const parsed = parseDictionary(next);
    if (!parsed) {
      setProblem(
        next.length > 100
          ? t("A dictionary holds at most 100 entries.")
          : t("Use unique spellings up to 50 characters each and at most 8 aliases per term."),
      );
      return false;
    }
    const current = dictionary(project);
    if (JSON.stringify(current) !== JSON.stringify(words)) {
      setWords(current);
      setProblem(t("The dictionary changed in another window. Check the entries and try again."));
      return false;
    }
    try {
      localStorage.setItem(dictionaryKey(project), JSON.stringify(parsed));
    } catch {
      setProblem(t("Unable to save the dictionary on this device."));
      return false;
    }
    setWords(parsed);
    setProblem("");
    return true;
  };
  const next = addTerms(words, draft);
  const add = () => {
    if (next === words || !save(next)) return;
    setDraft("");
    field.current?.focus();
  };
  const addAlias = () => {
    if (!alias?.value.trim()) return;
    const added = words.map((word) =>
      word.term === alias.term ? { ...word, aliases: [...word.aliases, alias.value] } : word,
    );
    if (save(added)) setAlias(null);
  };
  return (
    <SettingsRow
      id={project ? "speech-project-dictionary" : "speech-dictionary"}
      title={title}
      description={
        project
          ? t("Names and terms used in {project} only. They come before your own.", { project })
          : t("Names and terms to spell your way, saved on this device.")
      }
      status={problem && <span role="alert">{problem}</span>}
    >
      <div className="flex items-start gap-2">
        <textarea
          ref={field}
          rows={1}
          maxLength={5100}
          className="settings-textarea voice-words"
          placeholder={t("Add words, separated by commas")}
          aria-label={project ? t("Add words to the project dictionary") : t("Add words to your dictionary")}
          value={draft}
          onChange={(event) => setDraft(event.target.value)}
          onKeyDown={(event) => {
            if (event.nativeEvent.isComposing || event.keyCode === 229) return;
            if (event.key !== "Enter" || event.shiftKey) return;
            event.preventDefault();
            add();
          }}
        />
        <Button variant="secondary" disabled={next === words} onClick={add}>
          <Icon name="plus" className="size-4" />
          {t("Add")}
        </Button>
      </div>
      {words.length > 0 && (
        <ul aria-label={title} className="mt-2.5 flex flex-wrap gap-1.5">
          {words.map(({ term, aliases }) => (
            <li key={term} className="voice-word">
              <bdi className="font-medium">{term}</bdi>
              {aliases.length > 0 && (
                <span className="text-muted">
                  ← <bdi>{aliases.join(", ")}</bdi>
                </span>
              )}
              {alias?.term === term ? (
                <div className="w-32">
                  <Input
                    autoFocus
                    label={t("Alias for {term}", { term })}
                    hideLabel
                    placeholder={t("Misspelling")}
                    maxLength={50}
                    value={alias.value}
                    onChange={(event) => setAlias({ term, value: event.target.value })}
                    onBlur={() => setAlias(null)}
                    onKeyDown={(event) => {
                      if (event.nativeEvent.isComposing || event.keyCode === 229) return;
                      if (event.key === "Enter") {
                        event.preventDefault();
                        addAlias();
                      }
                      if (event.key !== "Escape") return;
                      event.preventDefault();
                      event.stopPropagation();
                      setAlias(null);
                      field.current?.focus();
                    }}
                  />
                </div>
              ) : (
                <SmallButton
                  size="xs"
                  variant="ghost"
                  disabled={aliases.length >= 8}
                  aria-label={t("Add an alias for {term}", { term })}
                  onClick={() => setAlias({ term, value: "" })}
                >
                  {t("Alias")}
                </SmallButton>
              )}
              <SmallButton
                size="icon-xs"
                variant="ghost"
                aria-label={t("Remove {term}", { term })}
                onClick={() => save(words.filter((word) => word.term !== term))}
              >
                <Icon name="close" className="size-3.5" />
              </SmallButton>
            </li>
          ))}
        </ul>
      )}
    </SettingsRow>
  );
}
