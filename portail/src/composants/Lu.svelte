<script lang="ts" generics="T extends { fraicheur: string; ancien: boolean }">
  // Le cadre d'une page du dossier : ce qui empêche de la lire, son contenu, puis de quand date
  // l'envoi de l'école, avec le bouton pour relire.
  import type { Snippet } from "svelte";
  import type { Lecture } from "../lib/lecture.svelte";
  import Empeche from "./Empeche.svelte";
  import RefreshCw from "@lucide/svelte/icons/refresh-cw";

  let { l, children }: { l: Lecture<T>; children: Snippet<[T]> } = $props();
</script>

<Empeche {l} />
{#if l.donnees}
  {@render children(l.donnees)}
  <div class="pied-lu">
    <p class={["fraicheur", l.donnees.ancien && "ancien"]}><span>{l.donnees.fraicheur}</span></p>
    <button type="button" class="lien" disabled={l.charge} onclick={l.charger}><RefreshCw size={18} /> Actualiser</button>
  </div>
{:else if l.charge && !l.refus}
  <p class="attente" role="status">Un instant…</p>
{/if}
