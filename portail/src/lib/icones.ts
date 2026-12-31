// L'icône de chaque rubrique (le `genre` d'un fait, la page qu'il ouvre). Inconnue : un point.
import CalendarDays from "@lucide/svelte/icons/calendar-days";
import NotebookPen from "@lucide/svelte/icons/notebook-pen";
import FileText from "@lucide/svelte/icons/file-text";
import ClipboardCheck from "@lucide/svelte/icons/clipboard-check";
import Wallet from "@lucide/svelte/icons/wallet";
import GraduationCap from "@lucide/svelte/icons/graduation-cap";
import Scale from "@lucide/svelte/icons/scale";
import CircleDot from "@lucide/svelte/icons/circle-dot";

const ICONES = {
  cours: CalendarDays,
  note: NotebookPen,
  bulletins: FileText,
  bulletin: FileText,
  absences: ClipboardCheck,
  frais: Wallet,
  examens: GraduationCap,
  discipline: Scale,
};
export const icone = (genre: string) => ICONES[genre as keyof typeof ICONES] ?? CircleDot;
