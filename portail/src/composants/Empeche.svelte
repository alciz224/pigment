<script lang="ts">
  // Ce qui empêche de lire un écran : le réseau, ou un refus de l'école. Si l'écran était déjà lu,
  // il reste dessous et on le dit ; une coupure n'est la faute de personne, donc pas de rouge.
  import type { Lecture } from "../lib/lecture.svelte";
  import Refus from "./Refus.svelte";
  import RefreshCw from "@lucide/svelte/icons/refresh-cw";
  import WifiOff from "@lucide/svelte/icons/wifi-off";

  let { l }: { l: Pick<Lecture<unknown>, "refus" | "coupe" | "charge" | "charger" | "donnees"> } = $props();
</script>

{#if l.refus && l.coupe && l.donnees}
  <div class="hors-ligne" role="alert">
    <WifiOff size={20} />
    <p>{l.refus} Ce qui suit a déjà été lu.</p>
    <button type="button" class="lien" disabled={l.charge} onclick={l.charger}>Réessayer</button>
  </div>
{:else if l.refus}
  {#if l.coupe}
    <div class="vide" role="alert"><WifiOff size={36} /><p>{l.refus}</p></div>
  {:else}
    <Refus message={l.refus} />
  {/if}
  <button type="button" class="principal" disabled={l.charge} onclick={l.charger}><RefreshCw size={20} /> Réessayer</button>
{/if}
