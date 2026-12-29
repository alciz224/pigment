// Une icône par espace du menu et par carte du jour : présentation seulement, aucune règle.
// Un code inconnu prend une icône neutre (le moteur peut ajouter des codes sans casser l'écran).
import type { Component } from "svelte";
import Sun from "@lucide/svelte/icons/sun";
import Users from "@lucide/svelte/icons/users";
import ClipboardCheck from "@lucide/svelte/icons/clipboard-check";
import NotebookPen from "@lucide/svelte/icons/notebook-pen";
import Wallet from "@lucide/svelte/icons/wallet";
import ShieldAlert from "@lucide/svelte/icons/shield-alert";
import UserRoundX from "@lucide/svelte/icons/user-round-x";
import CalendarOff from "@lucide/svelte/icons/calendar-off";
import Award from "@lucide/svelte/icons/award";
import CalendarDays from "@lucide/svelte/icons/calendar-days";
import MessageSquare from "@lucide/svelte/icons/message-square";
import Settings from "@lucide/svelte/icons/settings";
import Sparkles from "@lucide/svelte/icons/sparkles";
import ListChecks from "@lucide/svelte/icons/list-checks";
import Receipt from "@lucide/svelte/icons/receipt";
import HandCoins from "@lucide/svelte/icons/hand-coins";
import Inbox from "@lucide/svelte/icons/inbox";
import Smartphone from "@lucide/svelte/icons/smartphone";
import RefreshCw from "@lucide/svelte/icons/refresh-cw";
import FileCheck from "@lucide/svelte/icons/file-check";
import GraduationCap from "@lucide/svelte/icons/graduation-cap";
import UserCheck from "@lucide/svelte/icons/user-check";
import LayoutGrid from "@lucide/svelte/icons/layout-grid";

// eslint-disable-next-line @typescript-eslint/no-explicit-any
type Icone = Component<any>;

const ESPACES: Record<string, Icone> = {
  aujourdhui: Sun,
  eleves: Users,
  appel: ClipboardCheck,
  notes: NotebookPen,
  argent: Wallet,
  conduite: ShieldAlert,
  emploi_du_temps: CalendarDays,
  messages: MessageSquare,
  reglages: Settings,
};

const CARTES: Record<string, Icone> = {
  rentree: Sparkles,
  appel: ClipboardCheck,
  classes_sans_appel: ListChecks,
  notes: NotebookPen,
  periode: FileCheck,
  caisse: Wallet,
  arretes: Receipt,
  impayes: HandCoins,
  demandes: Inbox,
  incidents: ShieldAlert,
  conflits: RefreshCw,
  synchro: RefreshCw,
  saisies: Smartphone,
  avis_edt: MessageSquare,
  edt_propose: CalendarDays,
  edt_genes: CalendarOff,
  edt_absents: UserRoundX,
  messages: MessageSquare,
  decisions: GraduationCap,
  reinscriptions: UserCheck,
  resultats_examens: Award,
};

export const iconeEspace = (code: string): Icone => ESPACES[code] ?? LayoutGrid;
export const iconeCarte = (code: string): Icone => CARTES[code] ?? LayoutGrid;
