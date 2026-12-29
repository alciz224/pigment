<script lang="ts">
  // « Suivi des envois » (B42, D-101) : ce qui est parti, ce qui attend, qui n'a pas été joint et
  // pourquoi (D130, D132), le crédit restant. Le moteur rédige tout ; l'écran ne calcule rien.
  import { onMount } from "svelte";
  import { moteur, phrase, sessionFinie as finie } from "../lib/moteur";
  import type { DetailEnvoi, EcranSuiviEnvois, GroupeEnvoi, LigneEnvoi, OrigineEnvoi, PeriodeSuivi, Renvoi } from "../lib/types";
  import Refus from "../composants/Refus.svelte";
  import Send from "@lucide/svelte/icons/send";
  import Clock from "@lucide/svelte/icons/clock";
  import UserX from "@lucide/svelte/icons/user-x";
  import Search from "@lucide/svelte/icons/search";
  import SearchX from "@lucide/svelte/icons/search-x";
  import FilterX from "@lucide/svelte/icons/filter-x";
  import CalendarRange from "@lucide/svelte/icons/calendar-range";
  import CalendarDays from "@lucide/svelte/icons/calendar-days";
  import MessageSquareText from "@lucide/svelte/icons/message-square-text";
  import Smartphone from "@lucide/svelte/icons/smartphone";
  import Mail from "@lucide/svelte/icons/mail";
  import CircleCheck from "@lucide/svelte/icons/circle-check";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import Info from "@lucide/svelte/icons/info";
  import Users from "@lucide/svelte/icons/users";
  import ChevronUp from "@lucide/svelte/icons/chevron-up";
  import ChevronLeft from "@lucide/svelte/icons/chevron-left";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import IdCard from "@lucide/svelte/icons/id-card";
  import Ban from "@lucide/svelte/icons/ban";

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

  let v = $state<EcranSuiviEnvois | null>(null);
  let annee = $state("");
  let periode = $state<PeriodeSuivi | "">("");
  let origine = $state<OrigineEnvoi | "">("");
  let groupe = $state<GroupeEnvoi>("tous");
  let texte = $state("");
  let page = $state(1);
  let charge = $state(false);
  let envoi = $state(false);
  let refus = $state("");
  // Le message ouvert, et celui qu'on s'apprête à annuler.
  let detail = $state<DetailEnvoi | null>(null);
  let aAnnuler = $state("");
  let lecture = 0;
  let minuterie: ReturnType<typeof setTimeout> | undefined;

  const vue = () => ({ annee: annee || null, periode: periode || null, origine: origine || null, groupe, texte: texte.trim() || null, page });
  const fiche = $derived(visibles.includes("eleves.fiche") || visibles.includes("eleves.trouver"));

  onMount(() => {
    relire();
    return () => clearTimeout(minuterie);
  });

  function poser(e: EcranSuiviEnvois) {
    v = e;
    page = e.page;
    annee = e.annee ?? "";
    periode = e.periode;
    detail = null;
    aAnnuler = "";
  }
  async function relire() {
    clearTimeout(minuterie);
    const n = ++lecture;
    charge = true;
    refus = "";
    const e = await lire<EcranSuiviEnvois>("/bureau/suivi_envois", { vue: vue() });
    if (n !== lecture) return;
    charge = false;
    if (e) poser(e);
  }
  function filtrer() {
    page = 1;
    relire();
  }
  function chercher() {
    clearTimeout(minuterie);
    page = 1;
    minuterie = setTimeout(relire, 250);
  }
  function changerAnnee() {
    periode = "";
    filtrer();
  }
  function effacer() {
    texte = "";
    origine = "";
    groupe = "tous";
    filtrer();
  }
  function aller(p: number) {
    page = p;
    relire();
  }

  async function voir(message: string, combien?: number) {
    const n = lecture;
    const d = await lire<DetailEnvoi>("/bureau/suivi_envois/detail", { message, combien: combien ?? null });
    // La liste a changé pendant la lecture : ce détail n'a plus sa ligne.
    if (d && n === lecture) detail = d;
  }
  function basculer(l: LigneEnvoi) {
    if (detail?.message === l.message) detail = null;
    else voir(l.message);
  }
  async function annuler(l: LigneEnvoi) {
    envoi = true;
    refus = "";
    try {
      poser(await moteur.appeler<EcranSuiviEnvois>("/bureau/suivi_envois/annuler", { message: l.message, version: l.version, vue: vue() }));
    } catch (err) {
      if (finie(err)) sessionFinie();
      else refus = phrase(err);
    } finally {
      envoi = false;
    }
  }
</script>

{#snippet renvoi(r: Renvoi)}
  <span>{r.phrase}</span>
  {#if visibles.includes(r.ecran)}<button class="secondaire" onclick={() => ouvrir(r.ecran)}>{r.bouton}</button>{/if}
{/snippet}

{#if v}
  <header class="bandeau">
    <div>
      <h1>{v.titre}</h1>
      <p><Send size={17} /><span>{v.resume}</span></p>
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
    {#if v.hors_ligne || v.sans_canal}
      <ul class="annee-obstacles envoi-renvois">
        {#if v.hors_ligne}<li><TriangleAlert size={18} />{@render renvoi(v.hors_ligne)}</li>{/if}
        {#if v.sans_canal}<li><Smartphone size={18} />{@render renvoi(v.sans_canal)}</li>{/if}
      </ul>
    {/if}
    {#if v.credits.length}
      <ul class="envoi-credits" aria-label="Crédit">
        {#each v.credits as c (c.canal)}
          <li class={["envoi-credit", c.ton]}>
            {#if c.canal === "sms"}<Smartphone size={22} />{:else if c.canal === "whatsapp"}<MessageSquareText size={22} />{:else}<Mail size={22} />{/if}
            <strong>{c.libelle} : {c.reste}</strong>
            {#if c.alerte}<span class="envoi-alerte">{c.alerte}</span>{/if}
            {#if c.detail}<span class="doux">{c.detail}</span>{/if}
          </li>
        {/each}
      </ul>
    {/if}

    <ul class="cartes-filtre envoi-cartes" aria-label="Filtres">
      {#each v.cartes as c (c.groupe)}
        <li>
          <button class={["carte-filtre", c.ton, c.actif && "actif"]} aria-pressed={c.actif} onclick={() => { groupe = c.groupe; filtrer(); }}>
            <span class="carte-filtre-tete">{#if c.groupe === "tous"}<Send size={17} />{:else if c.groupe === "attente"}<Clock size={17} />{:else}<UserX size={17} />{/if} {c.titre}</span>
            <span class="carte-filtre-nombre">{c.nombre}</span>
            <span class="carte-filtre-detail">{c.detail}</span>
          </button>
        </li>
      {/each}
    </ul>

    {#if v.fait}<p class="bandeau-fait"><CircleCheck size={18} /> {v.fait}</p>{/if}
    {#if refus}<Refus message={refus} />{/if}

    <section class={["feuille", charge && "charge"]}>
      <div class="outils">
        <label class="saisie outil-recherche">
          <Search size={18} />
          <input id="chercher-envoi" bind:value={texte} oninput={chercher} placeholder="Chercher un message, un élève, un tuteur" autocomplete="off" aria-label="Chercher un message" />
        </label>
        <label class="saisie outil-classe">
          <MessageSquareText size={18} />
          <select id="suivi-origine" bind:value={origine} onchange={filtrer} aria-label="Quels messages">
            <option value="">Tous les messages</option>
            {#each v.origines as o (o.valeur)}<option value={o.valeur}>{o.libelle}</option>{/each}
          </select>
        </label>
        {#if v.periodes.length}
          <label class="saisie outil-classe">
            <CalendarDays size={18} />
            <select id="suivi-periode" bind:value={periode} onchange={filtrer} aria-label="Période">
              {#each v.periodes as p (p.valeur)}<option value={p.valeur}>{p.libelle}</option>{/each}
            </select>
          </label>
        {/if}
        {#if v.filtre}<button class="lien effacer" onclick={effacer}><FilterX size={16} /> Effacer les filtres</button>{/if}
      </div>

      {#if v.vide}
        <div class="vide-liste">
          {#if v.filtre}<SearchX size={34} />{:else}<Send size={34} />{/if}
          <p>{v.vide}</p>
          {#if v.filtre}<button class="secondaire" onclick={effacer}>Effacer les filtres</button>{/if}
        </div>
      {:else}
        <ul class="envois" aria-label="Messages">
          {#each v.lignes as l (l.message)}
            <li class="envoi-ligne">
              <div class="envoi-tete">
                <span class="ev-texte">
                  <span class="ev-titre">{l.titre}</span>
                  <span class="doux">{l.detail}</span>
                </span>
                <span class="envoi-etats">{#each l.etats as p (p.texte)}<span class={["pastille", p.ton]}>{p.texte}</span>{/each}</span>
                <button class="secondaire" aria-expanded={detail?.message === l.message} onclick={() => basculer(l)}>
                  {#if detail?.message === l.message}<ChevronUp size={17} /> Fermer{:else}<Users size={17} /> Voir qui l'a reçu{/if}
                </button>
                {#if l.annuler}<button class="lien" onclick={() => (aAnnuler = aAnnuler === l.message ? "" : l.message)}><Ban size={16} /> Annuler</button>{/if}
              </div>
              {#if aAnnuler === l.message && l.annuler}
                <div class="panneau-impaye envoi-confirmer">
                  <span>{l.annuler}</span>
                  <div class="panneau-actions">
                    <button class="secondaire" onclick={() => (aAnnuler = "")}>Le garder</button>
                    <button class="principal" disabled={envoi} onclick={() => annuler(l)}><Ban size={16} /> {envoi ? "…" : "Annuler ce message"}</button>
                  </div>
                </div>
              {/if}
              {#if detail?.message === l.message}
                <div class="envoi-detail">
                  <p class="envoi-contenu">{detail.contenu}</p>
                  <p class="doux">{detail.canaux}</p>
                  <ul class="envoi-personnes" aria-label="Destinataires">
                    {#each detail.destinataires as d (d.destinataire)}
                      <li class="envoi-personne">
                        <div><strong>{d.nom}</strong>{#if d.detail}<span class="doux">{d.detail}</span>{/if}</div>
                        <div><span class={["pastille", d.etat.ton]}>{d.etat.texte}</span>{#each d.raisons as r (r)}<span class="doux">{r}</span>{/each}</div>
                        {#if d.eleve && fiche}<button class="lien" onclick={() => ouvrir("eleves.fiche", undefined, d.eleve!)}><IdCard size={16} /> Fiche</button>{/if}
                      </li>
                    {/each}
                  </ul>
                  {#if detail.suite}<button class="lien" onclick={() => voir(l.message, detail!.suite!.nombre)}><Users size={16} /> {detail.suite.libelle}</button>{/if}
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
