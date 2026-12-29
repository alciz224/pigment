<script module lang="ts">
  // La classe et la période regardées, gardées le temps d'aller ailleurs et de revenir.
  let dernieres = { classe: "", periode: "" };
</script>

<script lang="ts">
  // « Bulletins » (B28, D-087) : lire, apprécier, distinguer, imprimer. Le bulletin est figé :
  // seules les appréciations et la distinction s'écrivent, et le moteur dit qui peut.
  import { onMount, tick } from "svelte";
  import { moteur, phrase, sessionFinie as finie } from "../lib/moteur";
  import type { EcranBulletins, Feuille, GroupeBulletins } from "../lib/types";
  import Refus from "../composants/Refus.svelte";
  import ChoixClasse from "../composants/ChoixClasse.svelte";
  import FeuilleBulletin from "../composants/FeuilleBulletin.svelte";
  import Fait from "../composants/Fait.svelte";
  import { regarder } from "./Moyennes.svelte";
  import FileText from "@lucide/svelte/icons/file-text";
  import CalendarRange from "@lucide/svelte/icons/calendar-range";
  import PenLine from "@lucide/svelte/icons/pen-line";
  import Award from "@lucide/svelte/icons/award";
  import HandCoins from "@lucide/svelte/icons/hand-coins";
  import Printer from "@lucide/svelte/icons/printer";
  import Search from "@lucide/svelte/icons/search";
  import SearchX from "@lucide/svelte/icons/search-x";
  import FilterX from "@lucide/svelte/icons/filter-x";
  import Sparkles from "@lucide/svelte/icons/sparkles";
  import ChevronLeft from "@lucide/svelte/icons/chevron-left";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import ArrowLeft from "@lucide/svelte/icons/arrow-left";
  import CircleCheck from "@lucide/svelte/icons/circle-check";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import Undo2 from "@lucide/svelte/icons/undo-2";
  import Check from "@lucide/svelte/icons/check";
  import Info from "@lucide/svelte/icons/info";
  import X from "@lucide/svelte/icons/x";

  let {
    lire,
    ouvrir,
    visibles,
    sessionFinie,
  }: {
    lire: <T>(chemin: string, corps?: object) => Promise<T | null>;
    ouvrir: (code: string) => void;
    visibles: string[];
    sessionFinie: () => void;
  } = $props();

  let v = $state<EcranBulletins | null>(null);
  let classe = $state(dernieres.classe);
  let periode = $state(dernieres.periode);
  let groupe = $state<GroupeBulletins>("tous");
  let texte = $state("");
  let charge = $state(false);
  let envoi = $state(false);
  let refus = $state("");
  let remplir = $state(false);
  // La feuille ouverte, et ce que l'on y a écrit.
  let f = $state<Feuille | null>(null);
  let generale = $state("");
  let textes = $state<Record<string, string>>({});
  let enregistre = $state(false);
  let distinguer = $state(false);
  let motif = $state("");
  // Les feuilles envoyées à l'imprimante, invisibles à l'écran.
  let aImprimer = $state<Feuille[]>([]);
  let lecture = 0;
  let minuterie: ReturnType<typeof setTimeout> | undefined;

  onMount(() => {
    relire();
    return () => clearTimeout(minuterie);
  });

  const vue = () => ({ classe: classe || null, periode: periode || null, groupe, texte: texte.trim() || null });

  async function relire() {
    clearTimeout(minuterie);
    const n = ++lecture;
    charge = true;
    const e = await lire<EcranBulletins>("/bureau/bulletins", { vue: vue() });
    if (n !== lecture) return;
    charge = false;
    if (e) poser(e);
  }
  function poser(e: EcranBulletins) {
    v = e;
    aImprimer = [];
    classe = e.classe ?? "";
    periode = e.periode ?? "";
    dernieres = { classe, periode };
  }
  function changerCadre() {
    groupe = "tous";
    texte = "";
    remplir = false;
    refus = "";
    relire();
  }
  function filtrer(g: GroupeBulletins) {
    groupe = g;
    remplir = false;
    relire();
  }
  function chercher() {
    clearTimeout(minuterie);
    minuterie = setTimeout(relire, 250);
  }
  function effacer() {
    groupe = "tous";
    texte = "";
    relire();
  }
  function suite() {
    if (!v?.suite) return;
    if (v.suite.ecran === "notes.moyennes") regarder(classe, periode);
    ouvrir(v.suite.ecran);
  }

  /** Une écriture, ou une lecture dont le refus se montre ici : rend la réponse, ou rien. */
  async function agir<T>(chemin: string, corps: object): Promise<T | null> {
    envoi = true;
    refus = "";
    try {
      return await moteur.appeler<T>(chemin, corps);
    } catch (err) {
      if (finie(err)) sessionFinie();
      else refus = phrase(err);
      return null;
    } finally {
      envoi = false;
    }
  }

  // --- La feuille ---------------------------------------------------------------------------
  function montrer(x: Feuille) {
    f = x;
    aImprimer = [];
    generale = x.appreciation ?? "";
    textes = Object.fromEntries(x.matieres.map((m) => [m.ligne, m.appreciation ?? ""]));
    distinguer = false;
    motif = x.distinction_motif ?? "";
  }
  async function voir(bulletin: string) {
    clearTimeout(minuterie);
    const x = await agir<Feuille>("/bureau/bulletins/feuille", { bulletin });
    if (!x) return;
    enregistre = false;
    montrer(x);
    await tick();
    window.scrollTo({ top: 0 });
  }
  const matieresChangees = $derived(
    f ? f.matieres.filter((m) => m.modifiable && (textes[m.ligne] ?? "").trim() !== (m.appreciation ?? "")) : [],
  );
  const generaleChangee = $derived(!!f?.peut_apprecier && generale.trim() !== (f.appreciation ?? ""));
  const change = $derived(generaleChangee || matieresChangees.length > 0);
  const place = $derived(f && v ? v.lignes.findIndex((l) => l.bulletin === f!.bulletin) : -1);

  /** Enregistre s'il y a quelque chose à enregistrer ; faux si le moteur a refusé. */
  async function enregistrer(): Promise<boolean> {
    if (!f || !change) return true;
    const x = await agir<Feuille>("/bureau/bulletins/apprecier", {
      envoi: {
        bulletin: f.bulletin,
        generale: generaleChangee ? { version: f.version, texte: generale } : null,
        matieres: matieresChangees.map((m) => ({ ligne: m.ligne, version: m.version, texte: textes[m.ligne] ?? "" })),
      },
    });
    if (!x) return false;
    montrer(x);
    enregistre = true;
    return true;
  }
  async function aller(pas: number) {
    const cible = v?.lignes[place + pas]?.bulletin;
    if (cible && (await enregistrer())) await voir(cible);
  }
  async function revenir() {
    if (!(await enregistrer())) return;
    quitter();
  }
  function quitter() {
    f = null;
    refus = "";
    relire();
  }
  async function poserDistinction(code: string | null) {
    if (!f || !(await enregistrer())) return;
    const x = await agir<Feuille>("/bureau/bulletins/distinguer", {
      bulletin: f.bulletin,
      distinction: code,
      motif: code ? motif : null,
    });
    if (x) montrer(x);
  }

  // --- La classe ----------------------------------------------------------------------------
  async function remplirLesVides() {
    lecture++;
    const e = await agir<EcranBulletins>("/bureau/bulletins/phrases", { vue: vue() });
    charge = false;
    if (!e) return;
    remplir = false;
    poser(e);
  }
  async function imprimer(feuilles: Feuille[] | null) {
    if (!feuilles?.length) return;
    aImprimer = feuilles;
    await tick();
    // Selon le poste, l'impression rend la main avant d'avoir lu la page : les feuilles restent
    // jusqu'au geste suivant.
    window.print();
  }
  async function imprimerLaListe() {
    // Ce que l'on imprime est ce que l'on voit : la recherche encore en route part d'abord.
    await relire();
    if (v?.imprimer) await imprimer(await agir<Feuille[]>("/bureau/bulletins/feuilles", { vue: vue() }));
  }
  async function imprimerUne() {
    if (!f || !(await enregistrer())) return;
    // La remise bloquée se vérifie au moment d'imprimer (D68).
    const x = await agir<Feuille>("/bureau/bulletins/feuille", { bulletin: f.bulletin });
    if (!x) return;
    montrer(x);
    await imprimer([x]);
  }
</script>

{#if f}
  <div class="bulletin-barre">
    <button class="secondaire" disabled={envoi} onclick={revenir}><ArrowLeft size={17} /> {change ? "Enregistrer et revenir" : "La classe"}</button>
    <span class="bulletin-place">
      <button class="secondaire" disabled={envoi || place <= 0} onclick={() => aller(-1)} aria-label="Élève précédent"><ChevronLeft size={18} /></button>
      <span>{place + 1} sur {v?.lignes.length}</span>
      <button class="secondaire" disabled={envoi || !v || place >= v.lignes.length - 1} onclick={() => aller(1)} aria-label="Élève suivant"><ChevronRight size={18} /></button>
    </span>
    <span class="bulletin-gestes">
      {#if change}
        <button class="lien" disabled={envoi} onclick={() => montrer(f!)}><Undo2 size={16} /> Annuler</button>
        <button class="principal" disabled={envoi} onclick={enregistrer}><Check size={17} /> {envoi ? "…" : "Enregistrer"}</button>
      {:else}
        {#if enregistre}<span class="bulletin-ok"><CircleCheck size={17} /> Enregistré</span>{/if}
        <button class="principal" disabled={envoi} onclick={imprimerUne}><Printer size={17} /> Imprimer</button>
      {/if}
    </span>
  </div>

  {#if refus}
    <Refus message={refus} />
    <p class="bulletin-refus"><button class="lien" onclick={quitter}>Revenir à la classe sans enregistrer</button></p>
  {/if}
  {#if f.retenu}
    <p class="info bulletin-retenu">
      <HandCoins size={18} /><span>{f.retenu}</span>
      {#if visibles.includes("argent.impayes")}<button class="lien" onclick={() => ouvrir("argent.impayes")}>Impayés</button>{/if}
    </p>
  {/if}
  {#if f.a_revoir}<p class="info bulletin-retenu"><TriangleAlert size={18} /><span>{f.a_revoir}</span></p>{/if}

  <div class="bulletin-aide">
    {#if f.proposition && generale.trim() !== f.proposition}
      <button class="bulletin-proposition" disabled={envoi} onclick={() => (generale = f!.proposition!)}>
        <Sparkles size={17} /><span><small>Phrase proposée, à reprendre et à changer librement</small>« {f.proposition} »</span>
      </button>
    {/if}
    {#if f.peut_distinguer}
      <button class="secondaire" aria-expanded={distinguer} disabled={envoi} onclick={() => (distinguer = !distinguer)}><Award size={17} /> {f.distinction ?? "Accorder une distinction"}</button>
    {/if}
  </div>
  {#if distinguer}
    <section class="panneau-suivi bulletin-distinction" aria-label="Distinction">
      <h3>Distinction de la période</h3>
      <div>
        <label for="motif-distinction">Motif (facultatif, pas imprimé)</label>
        <input id="motif-distinction" bind:value={motif} maxlength="200" autocomplete="off" />
      </div>
      <div class="bulletin-choix">
        {#each f.distinctions as d (d.code)}
          <button class={["secondaire", f.distinction_choisie === d.code && "choisie"]} aria-pressed={f.distinction_choisie === d.code} disabled={envoi} onclick={() => poserDistinction(d.code)}><Award size={16} /> {d.libelle}</button>
        {/each}
        {#if f.distinction_choisie}
          <button class="lien danger" disabled={envoi} onclick={() => poserDistinction(null)}><X size={16} /> Retirer</button>
        {/if}
      </div>
    </section>
  {/if}

  <FeuilleBulletin {f} saisie bind:generale bind:textes />
{:else if v}
  <header class="bandeau">
    <div>
      <h1>{v.titre}</h1>
      <p><FileText size={17} /><span>{v.resume || v.bloque}</span></p>
    </div>
  </header>

  {#if v.bloque}
    <div class="vide"><Info size={34} /><p>{v.bloque}</p></div>
  {:else}
    {#if v.fait}<Fait texte={v.fait} de={v} />{/if}
    {#if refus}<Refus message={refus} />{/if}

    <div class="outils conduite-cadre">
      <ChoixClasse id="classe-bulletins" classes={v.classes} bind:valeur={classe} change={changerCadre} disabled={envoi} />
      {#if v.periodes.length}
        <label class="saisie conduite-periode">
          <CalendarRange size={18} />
          <select id="periode-bulletins" bind:value={periode} onchange={changerCadre} disabled={envoi} aria-label="Période">
            {#each v.periodes as p (p.periode)}<option value={p.periode}>{p.libelle}</option>{/each}
          </select>
        </label>
      {/if}
    </div>

    {#if v.cartes.length}
      <ul class="cartes-filtre cartes-suivi" aria-label="Filtres">
        {#each v.cartes as c (c.groupe)}
          <li>
            <button class={["carte-filtre", c.ton, c.actif && "actif"]} aria-pressed={c.actif} disabled={envoi} onclick={() => filtrer(c.groupe)}>
              <span class="carte-filtre-tete">
                {#if c.groupe === "tous"}<FileText size={17} />{:else if c.groupe === "a_apprecier"}<PenLine size={17} />{:else if c.groupe === "distingues"}<Award size={17} />{:else}<HandCoins size={17} />{/if}
                {c.titre}
              </span>
              <span class="carte-filtre-nombre">{c.nombre}</span>
              <span class="carte-filtre-detail">{c.detail}</span>
            </button>
          </li>
        {/each}
      </ul>

      {#if remplir && v.propositions}
        <section class="panneau-suivi bulletin-remplir" aria-label="Phrases proposées">
          <h3>{v.propositions.titre}</h3>
          <ul class="cloture-savoir">{#each v.propositions.phrases as p (p)}<li>{p}</li>{/each}</ul>
          <p class="doux">Rien de déjà écrit n'est remplacé, et chaque phrase reste modifiable.</p>
          <div class="panneau-actions">
            <button class="secondaire" disabled={envoi} onclick={() => (remplir = false)}><X size={16} /> Pas maintenant</button>
            <button class="principal" disabled={envoi} onclick={remplirLesVides}><Check size={17} /> {envoi ? "…" : v.propositions.bouton}</button>
          </div>
        </section>
      {/if}

      <section class={["feuille moyennes-eleves", charge && "charge"]}>
        <div class="outils">
          <label class="saisie outil-recherche">
            <Search size={18} />
            <input bind:value={texte} oninput={chercher} placeholder="Chercher un élève" autocomplete="off" aria-label="Chercher un élève" />
          </label>
          {#if v.filtre}<button class="lien effacer" onclick={effacer}><FilterX size={16} /> Effacer</button>{/if}
          {#if v.propositions && !remplir}
            <button class="secondaire" disabled={envoi} onclick={() => (remplir = true)}><Sparkles size={17} /> Phrases proposées</button>
          {/if}
          {#if v.imprimer}
            <button class="principal bulletin-imprimer" disabled={envoi} onclick={imprimerLaListe}><Printer size={17} /> {envoi ? "…" : v.imprimer}</button>
          {/if}
        </div>

        {#if v.vide}
          <div class="vide-liste">
            <SearchX size={34} /><p>{v.vide}</p>
            <button class="secondaire" onclick={effacer}>Effacer les filtres</button>
          </div>
        {:else}
          <ul aria-label="Bulletins">
            {#each v.lignes as l (l.bulletin)}
              <li class="moyennes-eleve bulletin-eleve">
                <button class="moyennes-ligne" disabled={envoi} onclick={() => voir(l.bulletin)}>
                  <span class="moyennes-rang">{l.rang ?? "—"}</span>
                  <span class="moyennes-nom">
                    <strong>{l.nom_affiche}</strong>
                    {#if l.a_faire}<span class="absent-cours a-regler"><PenLine size={14} /> {l.a_faire}</span>{/if}
                    {#if l.appreciation}<span class="doux bulletin-mot">{l.appreciation}</span>{/if}
                    {#if l.retenu}<span class="absent-cours a-regler"><HandCoins size={14} /> À ne pas remettre</span>{/if}
                  </span>
                  {#if l.distinction}<span class="pastille info bulletin-prix"><Award size={14} /> {l.distinction}</span>{/if}
                  {#if l.mention}<span class={["pastille", l.ton]}>{l.mention}</span>{/if}
                  <span class="moyennes-valeur">{l.moyenne ?? "—"}</span>
                  <ChevronRight size={18} />
                </button>
              </li>
            {/each}
          </ul>
          <footer class="pied-liste"><span class="doux">{v.compte}</span></footer>
        {/if}
      </section>
    {:else}
      <div class={["feuille vide-liste", charge && "charge"]}>
        <FileText size={34} />
        <p>{v.vide}</p>
        {#if v.suite && visibles.includes(v.suite.ecran)}<button class="secondaire" onclick={suite}>{v.suite.bouton}</button>{/if}
      </div>
    {/if}
  {/if}
{/if}

{#if aImprimer.length}
  <div class="impression" aria-hidden="true">
    {#each aImprimer as x (x.bulletin)}<FeuilleBulletin f={x} />{/each}
  </div>
{/if}
