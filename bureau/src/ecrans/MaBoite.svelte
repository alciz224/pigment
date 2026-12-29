<script lang="ts">
  // « Ma boîte » (B44, D-103) : ce que l'école écrit à la personne, le plus récent d'abord.
  // Ouvrir un message le marque lu, et l'école le sait ; l'écran ne calcule rien.
  import { onMount } from "svelte";
  import { moteur, phrase, sessionFinie as finie } from "../lib/moteur";
  import type { EcranBoite, GroupeBoite, LigneBoite } from "../lib/types";
  import Refus from "../composants/Refus.svelte";
  import Inbox from "@lucide/svelte/icons/inbox";
  import Mail from "@lucide/svelte/icons/mail";
  import MailOpen from "@lucide/svelte/icons/mail-open";
  import Search from "@lucide/svelte/icons/search";
  import SearchX from "@lucide/svelte/icons/search-x";
  import FilterX from "@lucide/svelte/icons/filter-x";
  import ChevronDown from "@lucide/svelte/icons/chevron-down";
  import ChevronLeft from "@lucide/svelte/icons/chevron-left";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";

  let {
    lire,
    sessionFinie,
  }: {
    lire: <T>(chemin: string, corps?: object) => Promise<T | null>;
    sessionFinie: () => void;
  } = $props();

  let v = $state<EcranBoite | null>(null);
  let groupe = $state<GroupeBoite>("tous");
  let texte = $state("");
  let page = $state(1);
  let charge = $state(false);
  let refus = $state("");
  // Le message déplié, et ceux ouverts depuis ce filtre : lus, ils restent sous les yeux.
  let deplie = $state("");
  let ouverts = $state<string[]>([]);
  let lecture = 0;
  let minuterie: ReturnType<typeof setTimeout> | undefined;

  const vue = () => ({ groupe, texte: texte.trim() || null, page, ouverts });

  onMount(() => {
    relire();
    return () => clearTimeout(minuterie);
  });

  function poser(e: EcranBoite) {
    v = e;
    page = e.page;
  }
  async function relire() {
    clearTimeout(minuterie);
    const n = ++lecture;
    charge = true;
    const e = await lire<EcranBoite>("/bureau/ma_boite", { vue: vue() });
    if (n !== lecture) return;
    charge = false;
    if (e) poser(e);
  }
  function filtrer() {
    page = 1;
    deplie = "";
    ouverts = [];
    refus = "";
    relire();
  }
  function chercher() {
    clearTimeout(minuterie);
    minuterie = setTimeout(filtrer, 250);
  }
  function effacer() {
    texte = "";
    groupe = "tous";
    filtrer();
  }
  function aller(p: number) {
    page = p;
    deplie = "";
    relire();
  }

  async function ouvrir(l: LigneBoite) {
    refus = "";
    if (deplie === l.message) {
      deplie = "";
      return;
    }
    deplie = l.message;
    if (!l.a_lire) return;
    ouverts = [...ouverts, l.message];
    // Une lecture déjà partie ne doit pas remontrer ce message comme « à lire ».
    clearTimeout(minuterie);
    const n = ++lecture;
    try {
      const e = await moteur.appeler<EcranBoite>("/bureau/ma_boite/ouvrir", { message: l.message, vue: vue() });
      if (n !== lecture) return;
      charge = false;
      poser(e);
    } catch (err) {
      if (finie(err)) sessionFinie();
      else {
        refus = phrase(err);
        // Peut-être retiré par son auteur : il quitte la liste.
        relire();
      }
    }
  }
</script>

{#if v}
  <header class="bandeau">
    <div>
      <h1>{v.titre}</h1>
      <p><Inbox size={17} /><span>{v.resume}</span></p>
    </div>
  </header>

  <ul class="cartes-filtre boite-cartes" aria-label="Filtres">
    {#each v.cartes as c (c.groupe)}
      <li>
        <button class={["carte-filtre", c.ton, c.actif && "actif"]} aria-pressed={c.actif} onclick={() => { groupe = c.groupe; filtrer(); }}>
          <span class="carte-filtre-tete">{#if c.groupe === "tous"}<Inbox size={17} />{:else}<Mail size={17} />{/if} {c.titre}</span>
          <span class="carte-filtre-nombre">{c.nombre}</span>
          <span class="carte-filtre-detail">{c.detail}</span>
        </button>
      </li>
    {/each}
  </ul>

  {#if refus}<Refus message={refus} />{/if}

  <section class={["feuille", charge && "charge"]}>
    <div class="outils">
      <label class="saisie outil-recherche">
        <Search size={18} />
        <input id="chercher-boite" bind:value={texte} oninput={chercher} placeholder="Chercher un mot, un nom" autocomplete="off" aria-label="Chercher un message" />
      </label>
      {#if v.filtre}<button class="lien effacer" onclick={effacer}><FilterX size={16} /> Effacer les filtres</button>{/if}
    </div>

    {#if v.vide}
      <div class="vide-liste">
        {#if texte.trim()}<SearchX size={34} />{:else}<MailOpen size={34} />{/if}
        <p>{v.vide}</p>
        {#if v.filtre}<button class="secondaire" onclick={effacer}>Effacer les filtres</button>{/if}
      </div>
    {:else}
      <ul class="boite" aria-label="Messages">
        {#each v.lignes as l (l.message)}
          {const ouvert = $derived(deplie === l.message)}
          <li class={["boite-ligne", l.a_lire && "a-lire", ouvert && "ouverte"]}>
            <button class="boite-tete" aria-expanded={ouvert} onclick={() => ouvrir(l)}>
              <span class="boite-icone">{#if l.a_lire}<Mail size={20} />{:else}<MailOpen size={20} />{/if}</span>
              <span class="ev-texte">
                <span class="ev-titre">{l.titre}{#if l.a_lire}<span class="pastille info">À lire</span>{/if}</span>
                <span class="doux">{l.de}</span>
                {#if !ouvert}<span class="boite-debut">{l.debut}</span>{/if}
              </span>
              <span class="boite-quand">
                <span class="doux">{l.quand}</span>
                {#if l.annee}<span class="doux">{l.annee}</span>{/if}
              </span>
              <span class={["boite-fleche", ouvert && "ouverte"]}><ChevronDown size={18} /></span>
            </button>
            {#if ouvert}<p class="boite-contenu">{l.contenu}</p>{/if}
          </li>
        {/each}
      </ul>
      <footer class="pied-liste">
        <span class="doux">{v.compte}</span>
        {#if v.pages > 1}
          <span class="pages">
            <button class="secondaire" disabled={v.page <= 1} onclick={() => aller(v!.page - 1)} aria-label="Page précédente"><ChevronLeft size={17} /></button>
            <span>Page {v.page} sur {v.pages}</span>
            <button class="secondaire" disabled={v.page >= v.pages} onclick={() => aller(v!.page + 1)} aria-label="Page suivante"><ChevronRight size={17} /></button>
          </span>
        {/if}
      </footer>
    {/if}
  </section>
{/if}
