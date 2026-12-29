<script lang="ts">
  // « Réinscriptions » (B30, D-089). Le moteur dit qui peut l'être et à quel niveau ; l'école
  // coche ceux qui reviennent. La classe vient ensuite, à la répartition (D96).
  import { onMount } from "svelte";
  import { SvelteMap } from "svelte/reactivity";
  import { moteur, phrase, sessionFinie as finie } from "../lib/moteur";
  import type { ApercuReinscription, ChoixReinscription, EcranReinscription, GroupeReinscription, LigneReinscription } from "../lib/types";
  import ChoixClasse from "../composants/ChoixClasse.svelte";
  import Refus from "../composants/Refus.svelte";
  import Fait from "../composants/Fait.svelte";
  import UserCheck from "@lucide/svelte/icons/user-check";
  import CalendarRange from "@lucide/svelte/icons/calendar-range";
  import Users from "@lucide/svelte/icons/users";
  import UserPlus from "@lucide/svelte/icons/user-plus";
  import CircleCheck from "@lucide/svelte/icons/circle-check";
  import Hourglass from "@lucide/svelte/icons/hourglass";
  import Lock from "@lucide/svelte/icons/lock";
  import DoorOpen from "@lucide/svelte/icons/door-open";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import ArrowRight from "@lucide/svelte/icons/arrow-right";
  import Search from "@lucide/svelte/icons/search";
  import SearchX from "@lucide/svelte/icons/search-x";
  import FilterX from "@lucide/svelte/icons/filter-x";
  import IdCard from "@lucide/svelte/icons/id-card";
  import Wallet from "@lucide/svelte/icons/wallet";
  import HandCoins from "@lucide/svelte/icons/hand-coins";
  import Undo2 from "@lucide/svelte/icons/undo-2";
  import ChevronDown from "@lucide/svelte/icons/chevron-down";
  import ChevronLeft from "@lucide/svelte/icons/chevron-left";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import ListChecks from "@lucide/svelte/icons/list-checks";
  import Info from "@lucide/svelte/icons/info";
  import Check from "@lucide/svelte/icons/check";
  import X from "@lucide/svelte/icons/x";

  let {
    lire,
    ouvrir,
    visibles,
    sessionFinie,
  }: {
    lire: <T>(chemin: string, corps?: object) => Promise<T | null>;
    ouvrir: (code: string, inscription?: string, eleve?: string) => void;
    visibles: string[];
    sessionFinie: () => void;
  } = $props();

  let v = $state<EcranReinscription | null>(null);
  let annee = $state("");
  let classe = $state("");
  let groupe = $state<GroupeReinscription>("tous");
  let texte = $state("");
  let page = $state(1);
  let charge = $state(false);
  let envoi = $state(false);
  let refus = $state("");
  let ouverte = $state("");
  let annule = $state("");
  // Les cochés restent cochés d'une recherche à l'autre : une famille vient avec trois enfants.
  const coches = new SvelteMap<string, ChoixReinscription>();
  let apercu = $state<ApercuReinscription | null>(null);
  let arrivee = $state("");
  let lecture = 0;
  let minuterie: ReturnType<typeof setTimeout> | undefined;

  const restants = $derived(v?.lignes.filter((l) => l.cochable && !coches.has(l.inscription)) ?? []);

  onMount(() => {
    relire();
    return () => clearTimeout(minuterie);
  });

  const vue = () => ({ annee: annee || null, classe: classe || null, groupe, texte: texte.trim() || null, page });
  async function relire() {
    clearTimeout(minuterie);
    const n = ++lecture;
    charge = true;
    const e = await lire<EcranReinscription>("/bureau/reinscrire", { vue: vue() });
    if (n !== lecture) return;
    charge = false;
    if (e) poser(e);
  }
  function poser(e: EcranReinscription) {
    v = e;
    annee = e.annee ?? "";
    classe = e.classe ?? "";
    page = e.page;
    groupe = e.cartes.find((c) => c.actif)?.groupe ?? "tous";
  }
  function fermer() {
    ouverte = "";
    annule = "";
    apercu = null;
    refus = "";
  }
  function changer() {
    page = 1;
    fermer();
    relire();
  }
  function changerAnnee() {
    classe = "";
    coches.clear();
    effacer();
  }
  function filtrer(g: GroupeReinscription) {
    groupe = g;
    changer();
  }
  function chercher() {
    clearTimeout(minuterie);
    fermer();
    page = 1;
    minuterie = setTimeout(relire, 250);
  }
  function effacer() {
    groupe = "tous";
    texte = "";
    classe = "";
    changer();
  }
  function aller(p: number) {
    page = p;
    fermer();
    relire();
  }
  const choix = (l: LigneReinscription): ChoixReinscription => ({ inscription: l.inscription, niveau: l.niveau, serie: l.serie });
  function toucher(l: LigneReinscription) {
    if (!l.cochable) {
      const deja = ouverte === l.inscription;
      fermer();
      if (!deja) ouverte = l.inscription;
      return;
    }
    fermer();
    if (!coches.delete(l.inscription)) coches.set(l.inscription, choix(l));
  }
  function toutCocher() {
    fermer();
    for (const l of restants) coches.set(l.inscription, choix(l));
  }
  function choisirSerie(l: LigneReinscription, serie: string) {
    fermer();
    coches.set(l.inscription, { ...choix(l), serie: serie || null });
  }
  async function essayer<T>(chemin: string, corps: object): Promise<T | null> {
    // La réponse d'une lecture encore en route serait plus vieille que l'action.
    clearTimeout(minuterie);
    lecture++;
    charge = false;
    envoi = true;
    refus = "";
    try {
      return await moteur.appeler<T>(chemin, corps);
    } catch (err) {
      if (finie(err)) sessionFinie();
      else {
        refus = phrase(err);
        relire();
      }
      return null;
    } finally {
      envoi = false;
    }
  }
  async function preparer() {
    fermer();
    const a = await essayer<ApercuReinscription>("/bureau/reinscrire/apercu", { annee, choix: [...coches.values()] });
    if (!a) return;
    apercu = a;
    arrivee = a.arrivee?.date ?? "";
    window.scrollTo({ top: 0 });
  }
  async function confirmer() {
    const e = await essayer<EcranReinscription>("/bureau/reinscrire/confirmer", {
      vue: vue(),
      annee,
      choix: [...coches.values()],
      arrivee: arrivee || null,
    });
    if (!e) return;
    fermer();
    coches.clear();
    poser(e);
    window.scrollTo({ top: 0 });
  }
  async function annuler(l: LigneReinscription) {
    const e = await essayer<EcranReinscription>("/bureau/reinscrire/annuler", { vue: vue(), annee, inscription: l.annulable });
    if (!e) return;
    fermer();
    poser(e);
  }
</script>

{#if v}
  <header class="bandeau">
    <div>
      <h1>{v.titre}</h1>
      <p><UserCheck size={17} /><span>{v.resume || "L'année suivante"}</span></p>
    </div>
    {#if v.annees.length > 1}
      <label class="choix-annee">
        <CalendarRange size={18} />
        <select bind:value={annee} onchange={changerAnnee} disabled={envoi} aria-label="Année">
          {#each v.annees as a (a.annee)}<option value={a.annee}>{a.libelle}</option>{/each}
        </select>
      </label>
    {/if}
  </header>

  {#if v.bloque}
    <div class="vide">
      <Info size={34} />
      <p>{v.bloque}</p>
      {#if v.ouvrir_annee && visibles.includes(v.ouvrir_annee.ecran)}
        <button class="secondaire" onclick={() => ouvrir(v!.ouvrir_annee!.ecran)}>{v.ouvrir_annee.bouton} <ArrowRight size={16} /></button>
      {/if}
    </div>
  {:else if !v.cartes.length}
    <div class="vide"><Users size={34} /><p>{v.vide}</p></div>
  {:else}
    {#if v.fait}
      <Fait texte={v.fait} de={v} />
      {#if v.repartir && visibles.includes(v.repartir.ecran)}
        <p class="info absent-savoir"><Info size={18} /><span>La suite : donner une classe aux élèves réinscrits.</span><button class="secondaire" onclick={() => ouvrir(v!.repartir!.ecran)}>{v.repartir.bouton} <ArrowRight size={16} /></button></p>
      {/if}
    {/if}
    {#if v.refus.length}
      <ul class="avertissements reins-refus">{#each v.refus as r (r)}<li><TriangleAlert size={17} /> {r}</li>{/each}</ul>
    {/if}
    {#if refus && !ouverte && !apercu}<Refus message={refus} />{/if}

    {#if apercu}
      <section class="formulaire cloture-confirmer" aria-label="Confirmer les réinscriptions">
        <header class="entete">
          <span class="pastille-icone"><UserCheck size={24} /></span>
          <div><h1>{apercu.titre}</h1></div>
        </header>
        <div class="corps">
          <ul class="cloture-savoir">{#each apercu.a_savoir as s (s)}<li>{s}</li>{/each}</ul>
          {#if apercu.arrivee}
            <div>
              <label for="arrivee">Arrivés le</label>
              <input id="arrivee" type="date" min={apercu.arrivee.debut} max={apercu.arrivee.fin} bind:value={arrivee} />
              <p class="aide">{apercu.arrivee.aide}</p>
            </div>
          {/if}
          {#if refus}<Refus message={refus} />{/if}
          <div class="panneau-actions">
            <button class="secondaire" disabled={envoi} onclick={fermer}><X size={16} /> Pas maintenant</button>
            <button class="principal" disabled={envoi} onclick={confirmer}><Check size={18} /> {envoi ? "…" : apercu.bouton}</button>
          </div>
        </div>
      </section>
    {:else}
      {#if v.nature && !v.fait}<p class="info absent-savoir"><Info size={18} /><span>{v.nature}</span></p>{/if}
      {#if v.decisions}
        <p class="info absent-savoir">
          <Hourglass size={18} /><span>{v.decisions.phrase}</span>
          {#if visibles.includes(v.decisions.suite.ecran)}
            <button class="secondaire" onclick={() => ouvrir(v!.decisions!.suite.ecran)}>{v.decisions.suite.bouton} <ArrowRight size={16} /></button>
          {/if}
        </p>
      {/if}
    {/if}

    <ul class="cartes-filtre cartes-suivi reins-cartes" aria-label="Filtres">
      {#each v.cartes as c (c.groupe)}
        <li>
          <button class={["carte-filtre", c.ton, c.actif && "actif"]} aria-pressed={c.actif} disabled={envoi} onclick={() => filtrer(c.groupe)}>
            <span class="carte-filtre-tete">
              {#if c.groupe === "tous"}<Users size={17} />{:else if c.groupe === "a_reinscrire"}<UserPlus size={17} />{:else if c.groupe === "reinscrits"}<CircleCheck size={17} />{:else if c.groupe === "bloques"}<Lock size={17} />{:else if c.groupe === "pas_encore"}<Hourglass size={17} />{:else}<DoorOpen size={17} />{/if}
              {c.titre}
            </span>
            <span class="carte-filtre-nombre">{c.nombre}</span>
            <span class="carte-filtre-detail">{c.detail}</span>
          </button>
        </li>
      {/each}
    </ul>

    <section class={["feuille moyennes-eleves", charge && "charge"]}>
      <div class="outils">
        <label class="saisie outil-recherche">
          <Search size={18} />
          <input bind:value={texte} oninput={chercher} placeholder="Chercher un nom ou un matricule" autocomplete="off" aria-label="Chercher un élève" />
        </label>
        <ChoixClasse id="classe-reinscrire" classes={v.classes} bind:valeur={classe} change={changer} disabled={envoi} toutes={v.toutes} />
        {#if v.filtre}<button class="lien effacer" onclick={effacer}><FilterX size={16} /> Effacer</button>{/if}
        {#if restants.length > 1}
          <button class="lien reins-tout" disabled={envoi || charge} onclick={toutCocher}><ListChecks size={17} /> Tout cocher ({restants.length})</button>
        {/if}
      </div>
      {#if v.vide}
        <div class="vide-liste">
          {#if texte.trim()}<SearchX size={34} />{:else}<CircleCheck size={34} />{/if}
          <p>{v.vide}</p>
          {#if v.filtre}<button class="secondaire" onclick={effacer}>Tous les élèves</button>{/if}
        </div>
      {:else}
        <ul aria-label="Élèves">
          {#each v.lignes as l (l.inscription)}
            {const coche = $derived(coches.get(l.inscription))}
            <li class="moyennes-eleve reins-eleve" data-eleve={l.nom_affiche}>
              <div class={["reins-ligne", coche && "cochee"]}>
                <button
                  class="moyennes-ligne"
                  role={l.cochable ? "checkbox" : undefined}
                  aria-checked={l.cochable ? !!coche : undefined}
                  aria-expanded={l.cochable ? undefined : ouverte === l.inscription}
                  disabled={envoi}
                  onclick={() => toucher(l)}
                >
                  <span class={["reins-case", !l.cochable && "sans"]}>{#if l.cochable}<Check size={16} strokeWidth={3} />{/if}</span>
                  <span class="moyennes-nom">
                    <strong>{l.nom_affiche}</strong>
                    <span class="doux">{l.detail}</span>
                    {#each l.signaux as s (s)}<span class="absent-cours a-regler"><TriangleAlert size={14} /> {s}</span>{/each}
                  </span>
                  <span class={["pastille", l.ton, l.cochable && "fin-proposee"]}>{l.etat}</span>
                  {#if !l.cochable}<ChevronDown size={18} />{/if}
                </button>
                {#if l.series.length}
                  <select class="reins-serie" value={coche?.serie ?? l.serie ?? ""} disabled={envoi} aria-label={`Série de ${l.nom_affiche}`} onchange={(e) => choisirSerie(l, e.currentTarget.value)}>
                    <option value="" disabled>Série…</option>
                    {#each l.series as s (s.code)}<option value={s.code}>{s.libelle}</option>{/each}
                  </select>
                {/if}
                {#if l.cochable && visibles.includes("eleves.trouver")}
                  <button class="lien reins-fiche" aria-label={`Fiche de ${l.nom_affiche}`} title="Fiche" onclick={() => ouvrir("eleves.fiche", undefined, l.eleve)}><IdCard size={19} /></button>
                {/if}
              </div>
              {#if ouverte === l.inscription}
                <div class="panneau-suivi fin-panneau">
                  {#if annule === l.inscription}
                    <p>Annuler la réinscription de {l.nom_affiche} ? Ses frais de l'année sont retirés. On pourra la refaire.</p>
                  {/if}
                  {#if refus}<Refus message={refus} />{/if}
                  <div class="panneau-actions">
                    {#if annule === l.inscription}
                      <button class="secondaire" disabled={envoi} onclick={fermer}><X size={16} /> Garder</button>
                      <button class="principal danger" disabled={envoi} onclick={() => annuler(l)}><Undo2 size={16} /> {envoi ? "…" : "Annuler la réinscription"}</button>
                    {:else}
                      {#if visibles.includes("eleves.trouver")}
                        <button class="lien fin-fiche" onclick={() => ouvrir("eleves.fiche", undefined, l.eleve)}><IdCard size={16} /> Fiche</button>
                      {/if}
                      {#if l.annulable}
                        <button class="secondaire" onclick={() => (annule = l.inscription)}><Undo2 size={16} /> Annuler…</button>
                      {/if}
                      {#if l.bloque && visibles.includes("argent.impayes")}
                        <button class="secondaire" onclick={() => ouvrir("argent.impayes")}><HandCoins size={16} /> Impayés</button>
                      {/if}
                      {#if l.encaisser && visibles.includes("argent.encaisser")}
                        <button class="principal" onclick={() => ouvrir("argent.encaisser", l.encaisser!)}><Wallet size={16} /> Encaisser</button>
                      {/if}
                    {/if}
                  </div>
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

    {#if coches.size && !apercu}
      <div class="reins-barre">
        <strong>{coches.size} {coches.size > 1 ? "élèves cochés" : "élève coché"}</strong>
        <button class="lien" disabled={envoi} onclick={() => coches.clear()}>Tout décocher</button>
        <button class="principal" disabled={envoi || charge} onclick={preparer}><UserCheck size={18} /> Réinscrire…</button>
      </div>
    {/if}
  {/if}
{/if}
