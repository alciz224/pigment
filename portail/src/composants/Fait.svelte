<script lang="ts">
  // Un fait de la carte d'un élève : son icône, sa phrase, déjà écrits par le moteur.
  import type { Fait } from "../lib/types";
  import CalendarDays from "@lucide/svelte/icons/calendar-days";
  import NotebookPen from "@lucide/svelte/icons/notebook-pen";
  import ClipboardCheck from "@lucide/svelte/icons/clipboard-check";
  import Wallet from "@lucide/svelte/icons/wallet";
  import CircleDot from "@lucide/svelte/icons/circle-dot";

  const ICONES = { cours: CalendarDays, note: NotebookPen, absences: ClipboardCheck, frais: Wallet };
  let { fait }: { fait: Fait } = $props();
  const Icone = $derived(ICONES[fait.genre as keyof typeof ICONES] ?? CircleDot);
</script>

<li class="fait {fait.ton}">
  <span class="fait-icone"><Icone size={20} /></span>
  <span class="fait-texte">
    <small>{fait.titre}</small>
    <strong>{fait.texte}</strong>
    {#if fait.detail}<span>{fait.detail}</span>{/if}
  </span>
</li>
