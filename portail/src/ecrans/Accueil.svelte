<script lang="ts">
  // L'accueil (D-114) : une carte par élève suivi, ses faits déjà écrits par le moteur.
  import { onMount } from "svelte";
  import { lire, phrase, sansReseau } from "../lib/session.svelte";
  import { aller } from "../lib/ecrans.svelte";
  import { ajout, poserSurLEcran } from "../lib/appareil.svelte";
  import type { Accueil } from "../lib/types";
  import Barre from "../composants/Barre.svelte";
  import Refus from "../composants/Refus.svelte";
  import Fait from "../composants/Fait.svelte";
  import School from "@lucide/svelte/icons/school";
  import RefreshCw from "@lucide/svelte/icons/refresh-cw";
  import WifiOff from "@lucide/svelte/icons/wifi-off";
  import QrCode from "@lucide/svelte/icons/qr-code";
  import Smartphone from "@lucide/svelte/icons/smartphone";

  let a = $state<Accueil | null>(null);
  let refus = $state("");
  let coupe = $state(false);
  let charge = $state(true);
  let lu = 0;

  async function charger() {
    charge = true;
    try {
      a = await lire<Accueil>("/portail/accueil");
      refus = "";
      coupe = false;
      lu = Date.now();
    } catch (e) {
      refus = phrase(e);
      coupe = sansReseau(e);
    } finally {
      charge = false;
    }
  }
  onMount(() => {
    void charger();
    // Rouvert plus tard sur le téléphone : les nouvelles sont relues.
    const revoir = () => {
      if (!document.hidden && Date.now() - lu > 5 * 60_000 && !charge) void charger();
    };
    document.addEventListener("visibilitychange", revoir);
    return () => document.removeEventListener("visibilitychange", revoir);
  });
  const initiales = (nom: string) =>
    nom.replace(/\s*\(.*\)$/, "").split(/\s+/).slice(0, 2).map((m) => m.charAt(0).toUpperCase()).join("");
</script>

<Barre personne={a?.personne} />
<main class="page" aria-busy={charge}>
  {#if refus}
    {#if coupe && !a}
      <div class="vide"><WifiOff size={36} /><p>{refus}</p></div>
    {:else}
      <Refus message={refus} />
    {/if}
    <button type="button" class="principal" disabled={charge} onclick={charger}><RefreshCw size={20} /> Réessayer</button>
  {/if}
  {#if a}
    <h1>{a.bonjour}</h1>
    <p class="sous-titre">{a.phrase}</p>
    {#each a.eleves as e (e.inscription)}
      <section class="eleve" aria-label={e.nom_affiche}>
        <div class="eleve-tete">
          <span class="initiales" aria-hidden="true">{initiales(e.nom_affiche)}</span>
          <div>
            <h2>{e.nom_affiche}</h2>
            <p class="classe">{e.classe}</p>
            <p class="ecole"><School size={16} /><span>{e.ecole}</span></p>
          </div>
        </div>
        {#if e.situation}<p class="situation">{e.situation}</p>{/if}
        {#if e.faits.length}
          <ul class="faits">
            {#each e.faits as f (f.genre)}<Fait fait={f} />{/each}
          </ul>
        {/if}
        <p class={["fraicheur", e.ancien && "ancien"]}><RefreshCw size={15} /><span>{e.fraicheur}</span></p>
      </section>
    {/each}
    {#if a.relier}
      {#if a.eleves.length}
        <button type="button" class="secondaire" onclick={() => aller("relier")}><QrCode size={20} /><span>{a.relier.titre}<small>Un code à montrer à l'école</small></span></button>
      {:else}
        <section class="eleve">
          <h2>{a.relier.titre}</h2>
          <ol class="etapes">{#each a.relier.etapes as etape, i (i)}<li>{etape}</li>{/each}</ol>
          <button type="button" class="principal" onclick={() => aller("relier")}><QrCode size={20} /> Montrer mon code</button>
        </section>
      {/if}
    {/if}
    {#if ajout.comment === "bouton"}
      <button type="button" class="secondaire" onclick={poserSurLEcran}><Smartphone size={20} /><span>Garder le portail sous la main<small>Son icône, sur l'écran du téléphone</small></span></button>
    {:else if ajout.comment === "iphone"}
      <p class="info"><Smartphone size={20} /><span>Pour garder le portail sous la main : « Partager », puis « Sur l'écran d'accueil ».</span></p>
    {/if}
  {:else if charge && !refus}
    <p class="attente" role="status">Un instant…</p>
  {/if}
</main>
