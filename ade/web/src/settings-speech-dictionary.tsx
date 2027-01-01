import { Button } from "@rokartur/ui/button";
import { Input } from "@rokartur/ui/input";
import { useState } from "react";
import { useTranslation } from "./internationalization";
import { dictionary, dictionaryKey, parseDictionary, type Term } from "./speech-dictionary";

export function SpeechDictionary({ project }: { project?: string }) {
  const t = useTranslation();
  const [words, setWords] = useState(() => dictionary(project));
  const [term, setTerm] = useState("");
  const [aliases, setAliases] = useState("");
  const [edit, setEdit] = useState<Term>();
  const [problem, setProblem] = useState("");
  const title = project ? t("Project dictionary") : t("Your dictionary");
  const clear = () => {
    setEdit(undefined);
    setTerm("");
    setAliases("");
    setProblem("");
  };
  const save = (next: Term[]) => {
    if (next.length > 100) return setProblem(t("A dictionary holds at most 100 entries."));
    const parsed = parseDictionary(next);
    if (!parsed) return setProblem(t("Use unique spellings up to 50 characters each and at most 8 aliases per term."));
    try {
      const current = dictionary(project);
      if (JSON.stringify(current) !== JSON.stringify(words)) {
        setWords(current);
        setEdit(undefined);
        return setProblem(t("The dictionary changed in another window. Check the entries and try again."));
      }
      localStorage.setItem(dictionaryKey(project), JSON.stringify(parsed));
    } catch {
      return setProblem(t("Unable to save the dictionary on this device."));
    }
    setWords(parsed);
    clear();
  };
  return (
    <section aria-label={title} className="flex flex-col gap-2">
      <h3 className="text-sm font-medium">
        {title} · {words.length}/100
      </h3>
      {project && <p className="text-xs text-secondary break-all">{project}</p>}
      <p className="text-xs text-secondary">
        {t("Dictation uses up to 100 terms on this device, with project spellings first.")}
      </p>
      <form
        className="flex flex-wrap items-end gap-2"
        onSubmit={(event) => {
          event.preventDefault();
          const entry = { term, aliases: aliases.trim() ? aliases.split(",") : [] };
          save(edit ? words.map((item) => (item === edit ? entry : item)) : [...words, entry]);
        }}
      >
        <Input label={t("Preferred spelling")} value={term} onChange={(event) => setTerm(event.target.value)} />
        <Input
          label={t("Aliases, separated by commas")}
          value={aliases}
          onChange={(event) => setAliases(event.target.value)}
        />
        <Button type="submit" variant="secondary" disabled={!term.trim()}>
          {edit ? t("Save") : t("Add")}
        </Button>
        {edit && (
          <Button variant="ghost" type="button" onClick={clear}>
            {t("Cancel")}
          </Button>
        )}
      </form>
      {problem && (
        <p role="alert" className="text-sm text-danger">
          {problem}
        </p>
      )}
      <ul className="max-h-64 overflow-auto">
        {words.map((item) => (
          <li key={item.term} className="flex items-center gap-2 text-sm">
            <button
              type="button"
              className="min-h-control-sm min-w-0 flex-1 rounded-md px-2 text-left break-words hover:bg-hover active:bg-surface-pressed"
              aria-label={t("Edit spelling {term}", { term: item.term })}
              onClick={() => {
                setTerm(item.term);
                setAliases(item.aliases.join(", "));
                setEdit(item);
                setProblem("");
              }}
            >
              {item.term} <span className="text-secondary">{item.aliases.join(", ")}</span>
            </button>
            <Button
              size="sm"
              variant="ghost"
              aria-label={t("Remove spelling {term}", { term: item.term })}
              onClick={() => save(words.filter((word) => word !== item))}
            >
              {t("Remove")}
            </Button>
          </li>
        ))}
      </ul>
    </section>
  );
}
