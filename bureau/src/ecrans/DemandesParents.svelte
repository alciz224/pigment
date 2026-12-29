<script lang="ts">
  // « Demandes des parents » (B43, D-102) : ce que les familles envoient depuis leur portail
  // (D78), la plus ancienne d'abord, et de quoi répondre — prendre en charge, appliquer, refuser
  // en expliquant. Le moteur dit ce que la personne peut faire ; l'écran ne calcule rien.
  import { onMount, tick } from "svelte";
  import { moteur, phrase, sessionFinie as finie } from "../lib/moteur";
  import type { EcranDemandes, GroupeDemande, LigneDemande, TypeDemande } from "../lib/types";
  import Refus from "../composants/Refus.svelte";
  import Fait from "../composants/Fait.svelte";
  import Inbox from "@lucide/svelte/icons/inbox";
  import Hourglass from "@lucide/svelte/icons/hourglass";
  import CircleCheckBig from "@lucide/svelte/icons/circle-check-big";
  import CircleCheck from "@lucide/svelte/icons/circle-check";
  import CalendarRange from "@lucide/svelte/icons/calendar-range";
  import CalendarCheck from "@lucide/svelte/icons/calendar-check";
  import Phone from "@lucide/svelte/icons/phone";
  import PhoneCall from "@lucide/svelte/icons/phone-call";
  import Scale from "@lucide/svelte/icons/scale";
  import MessageSquareText from "@lucide/svelte/icons/message-square-text";
  import Search from "@lucide/svelte/icons/search";
  import SearchX from "@lucide/svelte/icons/search-x";
  import FilterX from "@lucide/svelte/icons/filter-x";
  import School from "@lucide/svelte/icons/school";
  import Info from "@lucide/svelte/icons/info";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import Eye from "@lucide/svelte/icons/eye";
  import Check from "@lucide/svelte/icons/check";
  import Reply from "@lucide/svelte/icons/reply";
  import Ban from "@lucide/svelte/icons/ban";
  import Send from "@lucide/svelte/icons/send";
  import X from "@lucide/svelte/icons/x";
  import IdCard from "@lucide/svelte/icons/id-card";
  import ChevronLeft from "@lucide/svelte/icons/chevron-left";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";

  let {
    lire,
    sessionFinie,
    ouvrir,
    visibles,
    pour,
  }: {
    lire: <T>(chemin: string, corps?: object) => Promise<T | null>;
    sessionFinie: () => void;
    ouvrir: (ecran: string, inscription?: string, eleve?: string) => void;
    visibles: string[];
    pour?: string;
  } = $props();

  type Quoi = "accepter" | "refuser" | "repondre";
  const icones = {
    justification_absence: CalendarCheck,
    modification_contact: Phone,
    recours_sanction: Scale,
    message: MessageSquareText,
  };
  let v = $state<EcranDemandes | null>(null);
  let annee = $state("");
  let groupe = $state<GroupeDemande>("a_traiter");
  let genre = $state<TypeDemande | "">("");
  let classe = $state("");
  let texte = $state("");
  // L'élève demandé par l'écran d'avant ; jamais affiché. « Effacer les filtres » l'oublie.
  // svelte-ignore state_referenced_locally
  let inscription = $state(pour ?? "");
  let page = $state(1);
  let charge = $state(false);
  let envoi = $state(false);
  let refus = $state("");
  let panneau = $state<{ demande: string; quoi: Quoi } | null>(null);
  let motif = $state("");
  let reponse = $state("");
  let lecture = 0;
  let minuterie: ReturnType<typeof setTimeout> | undefined;

  const vue = () => ({ annee: annee || null, groupe, type_demande: genre || null, classe: classe || null, texte: texte.trim() || null, inscription: inscription || null, page });
  const fiche = $derived(visibles.includes("eleves.fiche") || visibles.includes("eleves.trouver"));

  onMount(() => {
    relire();
    return () => clearTimeout(minuterie);
  });

  function poser(e: EcranDemandes) {
    v = e;
    page = e.page;
    annee = e.annee ?? "";
    // Un collègue a répondu entre-temps : ce formulaire n'a plus sa ligne.
    const l = e.lignes.find((x) => x.demande === panneau?.demande);
    if (panneau && !(l && (panneau.quoi === "accepter" ? l.accepter : panneau.quoi === "refuser" ? l.refuser : l.repondre))) panneau = null;
  }
  async function relire() {
    clearTimeout(minuterie);
    const n = ++lecture;
    charge = true;
    const e = await lire<EcranDemandes>("/bureau/demandes", { vue: vue() });
    if (n !== lecture) return;
    charge = false;
    if (e) poser(e);
  }
  function filtrer() {
    page = 1;
    panneau = null;
    refus = "";
    relire();
  }
  function chercher() {
    clearTimeout(minuterie);
    minuterie = setTimeout(filtrer, 250);
  }
  function changerAnnee() {
    classe = "";
    filtrer();
  }
  function effacer() {
    texte = "";
    genre = "";
    classe = "";
    inscription = "";
    groupe = "a_traiter";
    filtrer();
  }
  function aller(p: number) {
    page = p;
    panneau = null;
    relire();
  }

  async function ouvrirPanneau(l: LigneDemande, quoi: Quoi) {
    panneau = { demande: l.demande, quoi };
    refus = "";
    motif = l.accepter?.motif ?? "";
    reponse = quoi === "accepter" ? (l.accepter?.reponse ?? "") : "";
    await tick();
    document.querySelector<HTMLElement>(quoi === "accepter" && l.accepter?.choisir_motif ? "#demande-motif" : "#demande-reponse")?.focus();
  }

  async function agir(chemin: string, corps: object) {
    envoi = true;
    refus = "";
    // Une lecture déjà partie ne doit pas recouvrir ce que ce geste va montrer.
    clearTimeout(minuterie);
    const n = ++lecture;
    try {
      const e = await moteur.appeler<EcranDemandes>(chemin, { vue: vue(), ...corps });
      if (n !== lecture) return;
      panneau = null;
      poser(e);
    } catch (err) {
      if (finie(err)) sessionFinie();
      else {
        refus = phrase(err);
        // Peut-être déjà répondue, ou retirée par le parent : montrer où elle en est.
        relire();
      }
    } finally {
      envoi = false;
      if (n === lecture) charge = false;
    }
  }
  function repondre(l: LigneDemande, accepter: boolean) {
    agir("/bureau/demandes/repondre", {
      demande: l.demande,
      reponse: { accepter, motif: (accepter && l.accepter?.choisir_motif && motif) || null, reponse: reponse.trim() || null },
    });
  }
</script>

{#if v}
  <header class="bandeau">
    <div>
      <h1>{v.titre}</h1>
      <p><Inbox size={17} /><span>{v.resume}</span></p>
    </div>
    {#if v.annees.length > 1}
      <label class="choix-annee">
        <CalendarRange size={18} />
        <select bind:value={annee} onchange={changerAnnee} aria-label="Année">
          {#each v.annees as a (a.annee)}<option value={a.annee}>{a.libelle}</option>{/each}
        </select>
      </label>
    {/if}
  </header>

  {#if v.bloque}
    <div class="vide"><Info size={34} /><p>{v.bloque}</p></div>
  {:else}
    {#if v.hors_ligne}
      <ul class="annee-obstacles envoi-renvois">
        <li>
          <TriangleAlert size={18} /><span>{v.hors_ligne.phrase}</span>
          {#if visibles.includes(v.hors_ligne.ecran)}<button class="secondaire" onclick={() => ouvrir(v!.hors_ligne!.ecran)}>{v.hors_ligne.bouton}</button>{/if}
        </li>
      </ul>
    {/if}

    <ul class="cartes-filtre envoi-cartes" aria-label="Filtres">
      {#each v.cartes as c (c.groupe)}
        <li>
          <button class={["carte-filtre", c.ton, c.actif && "actif"]} aria-pressed={c.actif} onclick={() => { groupe = c.groupe; filtrer(); }}>
            <span class="carte-filtre-tete">{#if c.groupe === "a_traiter"}<Inbox size={17} />{:else if c.groupe === "en_retard"}<Hourglass size={17} />{:else}<CircleCheckBig size={17} />{/if} {c.titre}</span>
            <span class="carte-filtre-nombre">{c.nombre}</span>
            <span class="carte-filtre-detail">{c.detail}</span>
          </button>
        </li>
      {/each}
    </ul>

    {#if v.fait}<Fait texte={v.fait} de={v} />{/if}
    {#if refus && !panneau}<Refus message={refus} />{/if}

    <section class={["feuille", charge && "charge"]}>
      <div class="outils">
        <label class="saisie outil-recherche">
          <Search size={18} />
          <input id="chercher-demande" bind:value={texte} oninput={chercher} placeholder="Chercher un élève, un parent, un mot" autocomplete="off" aria-label="Chercher une demande" />
        </label>
        <label class="saisie outil-classe">
          <Inbox size={18} />
          <select id="demande-type" bind:value={genre} onchange={filtrer} aria-label="Quelles demandes">
            <option value="">Toutes les demandes</option>
            {#each v.types as t (t.valeur)}<option value={t.valeur}>{t.libelle}</option>{/each}
          </select>
        </label>
        <label class="saisie outil-classe">
          <School size={18} />
          <select bind:value={classe} onchange={filtrer} aria-label="Classe">
            <option value="">Toutes les classes</option>
            {#each v.classes as k (k.classe)}<option value={k.classe}>{k.libelle}</option>{/each}
          </select>
        </label>
        {#if v.filtre}<button class="lien effacer" onclick={effacer}><FilterX size={16} /> Effacer les filtres</button>{/if}
      </div>

      {#if v.vide}
        <div class="vide-liste">
          {#if v.filtre}<SearchX size={34} />{:else}<CircleCheck size={34} />{/if}
          <p>{v.vide}</p>
          {#if v.filtre}<button class="secondaire" onclick={effacer}>Effacer les filtres</button>{/if}
        </div>
      {:else}
        <ul class="demandes" aria-label="Demandes" inert={charge && !panneau}>
          {#each v.lignes as l (l.demande)}
            {const Icone = $derived(icones[l.type_demande])}
            <li class="demande-ligne" data-eleve={l.nom_affiche}>
              <div class="demande-tete">
                <span class="demande-icone"><Icone size={20} /></span>
                <span class="ev-texte">
                  <span class="ev-titre">{l.titre}</span>
                  <span>{l.nom_affiche} · {l.classe}</span>
                  <span class="doux"><PhoneCall size={13} /> {l.parent}</span>
                </span>
                <span class="demande-quand">
                  <span class="envoi-etats">
                    <span class={["pastille", l.etat.ton]}>{l.etat.texte}</span>
                    {#if l.attente}<span class={["pastille", l.attente.ton]}>{l.attente.texte}</span>{/if}
                  </span>
                  <span class="doux">{l.recue}</span>
                </span>
              </div>
              {#if l.sujet || l.contenu || l.motif}
                <div class="demande-corps">
                  {#if l.sujet}<strong>{l.sujet}</strong>{/if}
                  {#if l.contenu}<p class="demande-mots">« {l.contenu} »</p>{/if}
                  {#if l.motif}<span class="doux">{l.motif}</span>{/if}
                </div>
              {/if}
              {#each l.a_savoir as s (s)}<p class="demande-savoir"><Info size={15} /> {s}</p>{/each}
              {#if l.reponse}<p class="demande-reponse"><Reply size={15} /> <span>{l.reponse}</span></p>{/if}
              {#if l.pourquoi_pas}<p class="doux demande-savoir calme"><Info size={15} /> {l.pourquoi_pas}</p>{/if}

              {#if panneau?.demande === l.demande}
                {@render formulaire(l, panneau.quoi)}
              {:else}
                <div class="suivi-actions">
                  {#if l.accepter}<button class="principal" onclick={() => ouvrirPanneau(l, "accepter")}><Check size={17} /> {l.accepter.bouton}</button>{/if}
                  {#if l.repondre}
                    <button class="principal" onclick={() => ouvrirPanneau(l, "repondre")}><Reply size={17} /> Répondre</button>
                    <button class="secondaire" disabled={envoi} onclick={() => { reponse = ""; repondre(l, true); }}><Check size={17} /> Lu, rien à répondre</button>
                  {/if}
                  {#if l.refuser}<button class="secondaire" onclick={() => ouvrirPanneau(l, "refuser")}><Ban size={17} /> Refuser</button>{/if}
                  {#if l.prendre}<button class="secondaire" disabled={envoi} onclick={() => agir("/bureau/demandes/prendre", { demande: l.demande })}><Eye size={17} /> Je m'en occupe</button>{/if}
                  {#if fiche}<button class="lien" onclick={() => ouvrir("eleves.fiche", undefined, l.eleve)}><IdCard size={16} /> Fiche</button>{/if}
                </div>
              {/if}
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
{/if}

{#snippet formulaire(l: LigneDemande, quoi: Quoi)}
  {const oblige = $derived(quoi !== "accepter")}
  <form
    class="panneau-suivi demande-panneau"
    onsubmit={(e) => {
      e.preventDefault();
      repondre(l, quoi !== "refuser");
    }}
  >
    <h3>{quoi === "accepter" ? l.accepter?.bouton : quoi === "refuser" ? "Refuser" : "Répondre"} · {l.nom_affiche}</h3>
    {#if quoi === "accepter" && l.accepter}
      <p class="demande-aide"><Info size={15} /> {l.accepter.aide}</p>
      {#if l.accepter.choisir_motif}
        <span>
          <label for="demande-motif">Motif de l'absence</label>
          <select id="demande-motif" bind:value={motif}>
            <option value="">Choisir…</option>
            {#each v!.motifs as m (m.code)}<option value={m.code}>{m.libelle}</option>{/each}
          </select>
        </span>
      {/if}
    {/if}
    <span>
      <label for="demande-reponse">
        {quoi === "refuser" ? "Pourquoi" : "Réponse à la famille"} <span class="doux">{oblige ? "la famille le lira" : "facultatif"}</span>
      </label>
      <textarea id="demande-reponse" rows="3" maxlength="2000" bind:value={reponse}></textarea>
    </span>
    {#if refus}<Refus message={refus} />{/if}
    <div class="panneau-actions">
      <button type="button" class="secondaire" onclick={() => (panneau = null)}><X size={16} /> Fermer</button>
      <button class="principal" disabled={envoi || (oblige && !reponse.trim()) || (quoi === "accepter" && !!l.accepter?.choisir_motif && !motif)}>
        {#if quoi === "refuser"}<Ban size={16} /> Refuser{:else if quoi === "repondre"}<Send size={16} /> Envoyer{:else}<Check size={16} /> {l.accepter?.bouton}{/if}
      </button>
    </div>
  </form>
{/snippet}
