<script lang="ts">
  // Les élèves signalés (D119) : les premiers, puis tous à la demande. Une lecture, jamais une
  // sanction ; le moteur écrit chaque phrase.
  import type { AlerteLigne, SuiteAlertes } from "../lib/types";
  import ChevronDown from "@lucide/svelte/icons/chevron-down";
  import Gavel from "@lucide/svelte/icons/gavel";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";

  let { alertes, suite, prononcer }: {
    alertes: AlerteLigne[];
    suite: SuiteAlertes | null;
    prononcer?: (a: AlerteLigne) => void;
  } = $props();
  let tout = $state(false);
</script>

{#each suite && !tout ? alertes.slice(0, suite.visibles) : alertes as a (a.inscription)}
  <p class="incident-alerte sanction-alerte">
    <TriangleAlert size={18} />
    <span>{a.texte}</span>
    {#if prononcer}
      <button class="lien" onclick={() => prononcer(a)}><Gavel size={15} /> Prononcer</button>
    {/if}
  </p>
{/each}
{#if suite && !tout}
  <button class="lien alertes-suite" onclick={() => (tout = true)}><ChevronDown size={16} /> {suite.libelle}</button>
{/if}
