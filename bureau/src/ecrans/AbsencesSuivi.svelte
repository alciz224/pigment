<script lang="ts">
  // « Absences à suivre » (B13, D-071) : les absences à justifier, les justificatifs déposés,
  // les élèves au-dessus du seuil (D52), les classes sans appel (information, D-030), et de
  // quoi agir — justifier, noter un justificatif, refuser (D50, D51), écrire au tuteur. Une
  // ligne vaut toute la journée (D58). Le moteur rédige tout ; l'écran ne calcule rien.
  import { onMount, tick } from "svelte";
  import { moteur, phrase, sessionFinie as finie } from "../lib/moteur";
  import type { EcranSuivi, GroupeSuivi, LigneSuivi, StatutAbsence } from "../lib/types";
  import Refus from "../composants/Refus.svelte";
  import Fait from "../composants/Fait.svelte";
  import Avatar from "../composants/Avatar.svelte";
  import ClipboardList from "@lucide/svelte/icons/clipboard-list";
  import ClipboardX from "@lucide/svelte/icons/clipboard-x";
  import FileClock from "@lucide/svelte/icons/file-clock";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import CircleCheckBig from "@lucide/svelte/icons/circle-check-big";
  import Search from "@lucide/svelte/icons/search";
  import School from "@lucide/svelte/icons/school";
  import FilterX from "@lucide/svelte/icons/filter-x";
  import SearchX from "@lucide/svelte/icons/search-x";
  import CircleCheck from "@lucide/svelte/icons/circle-check";
  import Info from "@lucide/svelte/icons/info";
  import Phone from "@lucide/svelte/icons/phone";
  import Clock from "@lucide/svelte/icons/clock";
  import CalendarDays from "@lucide/svelte/icons/calendar-days";
  import MessageSquare from "@lucide/svelte/icons/message-square";
  import IdCard from "@lucide/svelte/icons/id-card";
  import Check from "@lucide/svelte/icons/check";
  import Paperclip from "@lucide/svelte/icons/paperclip";
  import Ban from "@lucide/svelte/icons/ban";
  import Smartphone from "@lucide/svelte/icons/smartphone";
  import ChevronLeft from "@lucide/svelte/icons/chevron-left";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import Send from "@lucide/svelte/icons/send";
  import X from "@lucide/svelte/icons/x";
  import ArrowRight from "@lucide/svelte/icons/arrow-right";

  let {
    lire,
    sessionFinie,
    ouvrir,
    visibles,
  }: {
    lire: <T>(chemin: string, corps?: object) => Promise<T | null>;
    sessionFinie: () => void;
    ouvrir: (ecran: string, inscription?: string, eleve?: string) => void;
    visibles: string[];
  } = $props();

  type Quoi = "justifiee" | "en_attente" | "refusee" | "ecrire";
  let v = $state<EcranSuivi | null>(null);
  let texte = $state("");
  let groupe = $state<GroupeSuivi>("a_traiter");
  let classe = $state("");
  let page = $state(1);
  let charge = $state(false);
  let refus = $state("");
  let envoi = $state(false);
  let panneau = $state<{ absence: string; quoi: Quoi } | null>(null);
  let motif = $state("");
  let justificatif = $state("");
  let commentaire = $state("");
  let contenu = $state("");
  let lecture = 0;
  let minuterie: ReturnType<typeof setTimeout> | undefined;

  const vue = () => ({ groupe, classe: classe || null, texte: texte.trim() || null, page });
  const titres: Record<Quoi, string> = {
    justifiee: "Justifier",
    en_attente: "Noter le justificatif déposé",
    refusee: "Refuser le justificatif",
    ecrire: "Écrire au tuteur",
  };

  onMount(async () => {
    await relire();
    document.querySelector<HTMLInputElement>("#chercher-absence")?.focus();
  });

  async function relire() {
    const n = ++lecture;
    charge = true;
    const e = await lire<EcranSuivi>("/bureau/absences_suivi", { vue: vue() });
    if (n !== lecture) return;
    charge = false;
    if (e) poser(e);
  }
  function poser(e: EcranSuivi) {
    v = e;
    page = e.page;
  }
  function chercher() {
    clearTimeout(minuterie);
    page = 1;
    minuterie = setTimeout(relire, 250);
  }
  function filtrer(g: GroupeSuivi) {
    groupe = g;
    page = 1;
    panneau = null;
    relire();
  }
  function effacer() {
    texte = "";
    groupe = "a_traiter";
    classe = "";
    page = 1;
    relire();
  }
  function aller(p: number) {
    page = p;
    relire();
  }

  async function ouvrirPanneau(l: LigneSuivi, quoi: Quoi) {
    panneau = { absence: l.absence, quoi };
    refus = "";
    motif = l.motif_code ?? "";
    justificatif = l.justificatif ?? "";
    commentaire = "";
    contenu = l.message ?? "";
    await tick();
    document.querySelector<HTMLElement>(quoi === "ecrire" ? "#message-absence" : quoi === "refusee" ? "#commentaire-absence" : "#motif-absence")?.focus();
  }

  async function agir(chemin: string, corps: object) {
    envoi = true;
    refus = "";
    try {
      poser(await moteur.appeler<EcranSuivi>(chemin, { vue: vue(), ...corps }));
      panneau = null;
    } catch (err) {
      if (finie(err)) sessionFinie();
      else refus = phrase(err);
    } finally {
      envoi = false;
    }
  }

  function decider(l: LigneSuivi, statut: StatutAbsence) {
    agir("/bureau/absences_suivi/decider", {
      absence: l.absence,
      version: l.version,
      demande: {
        statut,
        motif: statut === "refusee" ? null : motif || null,
        justificatif: statut === "refusee" ? null : justificatif || null,
        commentaire: commentaire.trim() || null,
      },
    });
  }
</script>

{#if v}
  <header class="bandeau">
    <div>
      <h1>{v.titre}</h1>
      <p><ClipboardList size={17} /><span>{v.resume}</span></p>
    </div>
  </header>

  {#if v.bloque}
    <div class="vide"><Info size={34} /><p>{v.bloque}</p></div>
  {:else}
    {#if v.sans_appel}<p class="info-suivi"><CalendarDays size={18} /> {v.sans_appel}</p>{/if}

    <ul class="cartes-filtre cartes-suivi" aria-label="Filtres">
      {#each v.cartes as c, i (c.groupe)}
        <li>
          <button class={["carte-filtre", c.ton, c.actif && "actif"]} aria-pressed={c.actif} onclick={() => filtrer(c.groupe)}>
            <span class="carte-filtre-tete">
              {#if i === 0}<ClipboardX size={17} />{:else if i === 1}<FileClock size={17} />{:else if i === 2}<TriangleAlert size={17} />{:else}<CircleCheckBig size={17} />{/if}
              {c.titre}
            </span>
            <span class="carte-filtre-nombre">{c.nombre}</span>
            <span class="carte-filtre-detail">{c.detail}</span>
          </button>
        </li>
      {/each}
    </ul>

    {#if v.fait}<Fait texte={v.fait} de={v} />{/if}
    {#if refus && !panneau}<Refus message={refus} />{/if}

    <section class={["feuille liste-suivi", charge && "charge"]}>
      <div class="outils">
        <label class="saisie outil-recherche">
          <Search size={18} />
          <input id="chercher-absence" bind:value={texte} oninput={chercher} placeholder="Chercher un nom ou un matricule" autocomplete="off" aria-label="Chercher un élève" />
        </label>
        <label class="saisie outil-classe">
          <School size={18} />
          <select bind:value={classe} onchange={() => filtrer(groupe)} aria-label="Classe">
            <option value="">Toutes les classes</option>
            {#each v.classes as k (k.classe)}<option value={k.classe}>{k.libelle}</option>{/each}
          </select>
        </label>
        {#if v.filtre}
          <button class="lien effacer" onclick={effacer}><FilterX size={16} /> Effacer les filtres</button>
        {/if}
      </div>
      {#if v.seuil}<p class="doux suivi-seuil"><TriangleAlert size={15} /> {v.seuil}</p>{/if}

      {#if v.vide}
        <div class="vide-liste">
          {#if v.filtre && groupe === "a_traiter"}<SearchX size={34} />{:else}<CircleCheck size={34} />{/if}
          <p>{v.vide}</p>
          {#if v.filtre}<button class="secondaire" onclick={effacer}>Effacer les filtres</button>{/if}
        </div>
      {:else}
        <ul class="suivi-lignes" aria-label="Absences">
          {#each v.lignes as l (l.absence)}
            <li class="suivi-ligne" data-eleve={l.nom_affiche}>
              <div class="suivi-tete">
                <Avatar nom={l.nom_affiche} />
                <span class="ev-texte">
                  <span class="ev-titre">{l.nom_affiche}</span>
                  <span class="doux">{l.classe}{l.matricule ? ` · ${l.matricule}` : ""}</span>
                  {#if l.contact}<span class="doux suivi-contact"><Phone size={13} /> {l.contact}</span>{/if}
                </span>
                <span class="suivi-quand">
                  <span class="suivi-quoi">{l.quoi}</span>
                  <span class="doux"><CalendarDays size={13} /> {l.quand}</span>
                  {#if l.delai}<span class={["suivi-delai", l.delai_depasse && "depasse"]}><Clock size={13} /> {l.delai}</span>{/if}
                </span>
              </div>
              <div class="suivi-etat">
                <span class={["pastille", l.ton]}>{l.etat}</span>
                {#if l.au_dessus_du_seuil}<span class="pastille alerte">Au-dessus du seuil</span>{/if}
                {#if l.motif}<span class="doux suivi-motif"><Paperclip size={14} /> {l.motif}</span>{/if}
              </div>
              {#if l.demande_parent}
                <p class="suivi-demande">
                  <Smartphone size={15} /> <span>{l.demande_parent}</span>
                  {#if visibles.includes("messages.demandes")}<button class="lien" onclick={() => ouvrir("messages.demandes", l.inscription)}><ArrowRight size={15} /> Voir la demande</button>{/if}
                </p>
              {/if}
              {#if l.pourquoi_pas && v.peut_justifier}<p class="doux suivi-pourquoi"><Info size={14} /> {l.pourquoi_pas}</p>{/if}
              <div class="suivi-actions">
                {#if l.peut_justifier}
                  <button class="principal" onclick={() => ouvrirPanneau(l, "justifiee")}><Check size={17} /> Justifier</button>
                {/if}
                {#if l.peut_deposer}
                  <button class="secondaire" onclick={() => ouvrirPanneau(l, "en_attente")}><FileClock size={17} /> Justificatif déposé</button>
                {/if}
                {#if l.peut_refuser}
                  <button class="secondaire" onclick={() => ouvrirPanneau(l, "refusee")}><Ban size={17} /> Refuser</button>
                {/if}
                {#if l.ecrire_a}
                  <button class="secondaire" onclick={() => ouvrirPanneau(l, "ecrire")}><MessageSquare size={17} /> Écrire au tuteur</button>
                {/if}
                {#if visibles.includes("eleves.fiche") || visibles.includes("eleves.trouver")}
                  <button class="lien" onclick={() => ouvrir("eleves.fiche", undefined, l.eleve)}><IdCard size={16} /> Fiche</button>
                {/if}
              </div>

              {#if panneau?.absence === l.absence}
                {@render formulaire(l, panneau.quoi)}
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

{#snippet formulaire(l: LigneSuivi, quoi: Quoi)}
  <form
    class="panneau-suivi"
    onsubmit={(e) => {
      e.preventDefault();
      if (quoi === "ecrire") agir("/bureau/absences_suivi/ecrire", { inscription: l.ecrire_a, contenu });
      else decider(l, quoi);
    }}
  >
    <h3>{titres[quoi]} · {l.nom_affiche}, {l.quand}</h3>
    {#if quoi === "ecrire"}
      <label for="message-absence">Message aux tuteurs</label>
      <textarea id="message-absence" rows="3" bind:value={contenu}></textarea>
    {:else}
      {#if quoi !== "refusee"}
        <div class="suivi-champs">
          <span>
            <label for="motif-absence">Motif</label>
            <select id="motif-absence" bind:value={motif}>
              <option value="">Choisir…</option>
              {#each v!.motifs as m (m.code)}<option value={m.code}>{m.libelle}</option>{/each}
            </select>
          </span>
          <span>
            <label for="piece-absence">Pièce présentée {#if quoi === "en_attente"}<span class="doux">facultatif</span>{/if}</label>
            <select id="piece-absence" bind:value={justificatif}>
              <option value="">Choisir…</option>
              {#each v!.justificatifs as j (j.code)}<option value={j.code}>{j.libelle}</option>{/each}
            </select>
          </span>
        </div>
      {/if}
      <label for="commentaire-absence">Commentaire <span class="doux">facultatif</span></label>
      <input id="commentaire-absence" bind:value={commentaire} autocomplete="off" placeholder={quoi === "refusee" ? "Par exemple : mot non signé" : "Par exemple : hospitalisé deux jours"} />
    {/if}
    {#if refus}<Refus message={refus} />{/if}
    <div class="panneau-actions">
      <button type="button" class="secondaire" onclick={() => (panneau = null)}><X size={16} /> Annuler</button>
      <button class="principal" disabled={envoi}>
        {#if quoi === "ecrire"}<Send size={16} /> Envoyer{:else if quoi === "refusee"}<Ban size={16} /> Refuser{:else if quoi === "en_attente"}<FileClock size={16} /> Enregistrer{:else}<Check size={16} /> Justifier{/if}
      </button>
    </div>
  </form>
{/snippet}
