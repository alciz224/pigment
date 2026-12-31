<script lang="ts">
  // Ce qu'on peut faire depuis une page : le moteur dit quoi, et où cela mène.
  import type { Geste } from "../lib/types";
  import { aller } from "../lib/ecrans.svelte";
  import Icone from "./Icone.svelte";

  let { gestes }: { gestes: Geste[] } = $props();
</script>

{#each gestes as g (g.libelle)}
  <button type="button" class={g.principal ? "principal" : "ouvrir"} onclick={() => aller(g.ouvre)}><Icone genre={g.genre} /> {g.libelle}</button>
{/each}
