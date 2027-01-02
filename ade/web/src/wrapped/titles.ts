// The job titles a year can earn, after T3 Code at 3f4e5a2 (MIT, public/licenses/t3-code-MIT.txt).
import type { WrappedTitle } from "./report";
import { useGT } from "./gt";

export function useWrappedTitle(title: WrappedTitle): string {
  const gt = useGT();
  switch (title) {
    case "airTrafficController":
      return gt`Air Traffic Controller`;
    case "middleManager":
      return gt`Middle Manager`;
    case "absenteeBoss":
      return gt`Absentee Boss`;
    case "speedrunner":
      return gt`Sprinter`;
    case "nightShift":
      return gt`Night Shift`;
    case "openingShift":
      return gt`Opening Shift`;
    case "weekendWarrior":
      return gt`Weekend Shift`;
    case "freeAgent":
      return gt`Free Agent`;
    case "regular":
      return gt`Regular`;
  }
}
