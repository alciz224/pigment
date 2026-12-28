<script lang="ts">
  // « Synchronisation » (B37, D-096) : où en est l'échange avec le cloud, le lancer, relier
  // l'école. L'échange se fait au serveur : quitter l'écran ne l'arrête pas.
  import { onMount } from "svelte";
  import { moteur, phrase, sessionFinie as finie } from "../lib/moteur";
  import type { EcranSynchro } from "../lib/types";
  import Refus from "../composants/Refus.svelte";
  import RefreshCw from "@lucide/svelte/icons/refresh-cw";
  import Cloud from "@lucide/svelte/icons/cloud";
  import CloudOff from "@lucide/svelte/icons/cloud-off";
  import CloudCheck from "@lucide/svelte/icons/cloud-check";
  import CloudAlert from "@lucide/svelte/icons/cloud-alert";
  import CircleCheck from "@lucide/svelte/icons/circle-check";
  import KeyRound from "@lucide/svelte/icons/key-round";
  import Globe from "@lucide/svelte/icons/globe";
  import Link2 from "@lucide/svelte/icons/link-2";
  import Check from "@lucide/svelte/icons/check";
  import X from "@lucide/svelte/icons/x";

  let {
    lire,
    sessionFinie,
  }: {
    lire: <T>(chemin: string, corps?: object) => Promise<T | null>;
    sessionFinie: () => void;
  } = $props();

  let v = $state<EcranSynchro | null>(null);
  let relier = $state(false);
  let adresse = $state("");
  let cle = $state("");
  let envoi = $state(false);
  let refus = $state("");
  let attente: ReturnType<typeof setTimeout> | undefined;

  const Icone = $derived(
    !v?.relie ? CloudOff : v.en_cours ? RefreshCw : v.etat.ton === "bon" ? CloudCheck : v.etat.ton === "neutre" ? Cloud : CloudAlert,
  );

  onMount(() => {
    relire();
    return () => clearTimeout(attente);
  });

  // Tant que l'échange dure, l'écran se relit ; un formulaire ouvert n'est pas touché.
  function poser(e: EcranSynchro) {
    v = e;
    clearTimeout(attente);
    if (e.en_cours) attente = setTimeout(relire, 3000);
  }
  async function relire() {
    const e = await lire<EcranSynchro>("/bureau/synchro");
    if (e && !envoi) poser(e);
  }
  async function agir(chemin: string, corps: object = {}) {
    envoi = true;
    refus = "";
    try {
      const e = await moteur.appeler<EcranSynchro>(`/bureau/synchro/${chemin}`, corps);
      relier = false;
      cle = "";
      poser(e);
    } catch (err) {
      if (finie(err)) return sessionFinie();
      refus = phrase(err);
    } finally {
      envoi = false;
    }
  }
  function ouvrirFormulaire() {
    adresse = v?.adresse ?? "";
    cle = "";
    refus = "";
    relier = true;
  }
</script>

{#if v}
  <header class="bandeau">
    <div>
      <h1>{v.titre}</h1>
      <p><RefreshCw size={17} /><span>{v.resume}</span></p>
    </div>
  </header>

  {#if v.fait}
    <p class="bandeau-fait"><CircleCheck size={18} /> <span>{v.fait}</span></p>
  {/if}

  <section class="feuille synchro-etat" aria-live="polite">
    <span class={["synchro-icone", v.etat.ton, v.en_cours && "tourne"]}><Icone size={30} /></span>
    <div>
      <h2>{v.etat.titre}</h2>
      <p class="doux">{v.etat.detail}</p>
    </div>
    {#if v.faits.length}
      <dl class="synchro-faits">
        {#each v.faits as f (f.libelle)}
          <div><dt>{f.libelle}</dt><dd>{f.valeur}</dd></div>
        {/each}
      </dl>
    {/if}
    {#if !relier}
      <div class="synchro-actions">
        {#if refus}<Refus message={refus} />{/if}
        {#if v.relie}
          <button class="principal" disabled={envoi || v.en_cours} onclick={() => agir("lancer")}>
            <RefreshCw size={18} /> {envoi || v.en_cours ? "Échange en cours…" : "Synchroniser maintenant"}
          </button>
          {#if v.peut_relier}<button class="lien" disabled={envoi} onclick={ouvrirFormulaire}><KeyRound size={16} /> Changer la clé…</button>{/if}
        {:else if v.peut_relier}
          <button class="principal" onclick={ouvrirFormulaire}><Link2 size={18} /> Relier au cloud…</button>
        {/if}
      </div>
    {/if}
  </section>

  {#if relier}
    <form class="formulaire cloture-confirmer annee-panneau prog-feuille" onsubmit={(ev) => { ev.preventDefault(); agir("relier", { adresse, cle }); }}>
      <header class="entete">
        <span class="pastille-icone"><Link2 size={24} /></span>
        <div><h1>{v.relie ? "Changer la clé" : "Relier au cloud"}</h1><p>L'adresse et la clé sont remises par le service Pigment.</p></div>
      </header>
      <div class="corps">
        <span>
          <label class="etiquette" for="synchro-adresse">Adresse du cloud</label>
          <span class="saisie"><Globe size={18} /><input id="synchro-adresse" bind:value={adresse} oninput={() => (refus = "")} autocomplete="off" spellcheck="false" /></span>
        </span>
        <span>
          <label class="etiquette" for="synchro-cle">Clé de l'école</label>
          <span class="saisie"><KeyRound size={18} /><input id="synchro-cle" bind:value={cle} oninput={() => (refus = "")} autocomplete="off" spellcheck="false" /></span>
          <small class="doux">Une longue suite de lettres et de chiffres : la copier et la coller.</small>
        </span>
        {#if refus}<Refus message={refus} />{/if}
        <div class="panneau-actions">
          <button type="button" class="secondaire" disabled={envoi} onclick={() => { relier = false; refus = ""; }}><X size={16} /> Annuler</button>
          <button class="principal" disabled={envoi || !adresse.trim() || !cle.trim()}><Check size={18} /> {envoi ? "Un instant…" : "Relier"}</button>
        </div>
      </div>
    </form>
  {/if}

  {#if v.conflits.length}
    <h2 class="droits-titre">Désaccords avec le cloud</h2>
    <ul class="synchro-conflits">
      {#each v.conflits as c (c.id)}
        <li class="feuille">
          <strong>{c.titre}</strong>
          <span class="doux">{c.detail}</span>
          {#each c.differences as d (d.quoi)}
            <dl class="synchro-faits">
              <div><dt>{d.quoi}, ici</dt><dd>{d.ici}</dd></div>
              <div><dt>{d.quoi}, au cloud</dt><dd>{d.cloud}</dd></div>
            </dl>
          {/each}
          {#if c.a_trancher}
            <div class="panneau-actions">
              <button class="secondaire" disabled={envoi} onclick={() => agir("trancher", { conflit: c.id, choix: "garder_ici" })}>Garder celle d'ici</button>
              <button class="secondaire" disabled={envoi} onclick={() => agir("trancher", { conflit: c.id, choix: "prendre_recue" })}>Prendre celle du cloud</button>
            </div>
          {/if}
        </li>
      {/each}
    </ul>
  {/if}
{:else}
  <p class="doux">Un instant…</p>
{/if}
