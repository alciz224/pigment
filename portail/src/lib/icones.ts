// L'icône de chaque rubrique (le `genre` d'un fait, d'un choix ou d'un bouton ; la page ouverte). Inconnue : un point.
import CalendarDays from "@lucide/svelte/icons/calendar-days";
import NotebookPen from "@lucide/svelte/icons/notebook-pen";
import FileText from "@lucide/svelte/icons/file-text";
import ClipboardCheck from "@lucide/svelte/icons/clipboard-check";
import Wallet from "@lucide/svelte/icons/wallet";
import GraduationCap from "@lucide/svelte/icons/graduation-cap";
import Scale from "@lucide/svelte/icons/scale";
import Mail from "@lucide/svelte/icons/mail";
import Send from "@lucide/svelte/icons/send";
import MessageSquare from "@lucide/svelte/icons/message-square";
import Phone from "@lucide/svelte/icons/phone";
import User from "@lucide/svelte/icons/user";
import Undo2 from "@lucide/svelte/icons/undo-2";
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
  messages: Mail,
  message: Mail,
  demandes: Send,
  demande: Send,
  ecrire: MessageSquare,
  telephone: Phone,
  eleve: User,
  retrait: Undo2,
};
export const icone = (genre: string) => ICONES[genre as keyof typeof ICONES] ?? CircleDot;
