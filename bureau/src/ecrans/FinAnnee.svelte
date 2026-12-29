<script lang="ts">
  // « Décisions de fin d'année » (B29, D-088). Le moteur propose et rédige ; l'école confirme ce
  // qu'elle voit, ou choisit élève par élève.
  import { onMount, tick } from "svelte";
  import { moteur, phrase, sessionFinie as finie } from "../lib/moteur";
  import type { Ailleurs, DecisionFinAnnee, EcranFinAnnee, GroupeDecisions, LigneFinAnnee } from "../lib/types";
  import ChoixClasse from "../composants/ChoixClasse.svelte";
  import Refus from "../composants/Refus.svelte";
  import Fait from "../composants/Fait.svelte";
  import GraduationCap from "@lucide/svelte/icons/graduation-cap";
  import CalendarRange from "@lucide/svelte/icons/calendar-range";
  import Users from "@lucide/svelte/icons/users";
  import CircleCheck from "@lucide/svelte/icons/circle-check";
  import CircleHelp from "@lucide/svelte/icons/circle-help";
  import Repeat from "@lucide/svelte/icons/repeat";
  import Hourglass from "@lucide/svelte/icons/hourglass";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import ArrowRight from "@lucide/svelte/icons/arrow-right";
  import School from "@lucide/svelte/icons/school";
  import Search from "@lucide/svelte/icons/search";
  import SearchX from "@lucide/svelte/icons/search-x";
  import FilterX from "@lucide/svelte/icons/filter-x";
  import IdCard from "@lucide/svelte/icons/id-card";
  import ChevronDown from "@lucide/svelte/icons/chevron-down";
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

  let v = $state<EcranFinAnnee | null>(null);
  let annee = $state("");
  let classe = $state("");
  let groupe = $state<GroupeDecisions>("tous");
  let texte = $state("");
  let charge = $state(false);
  let envoi = $state(false);
  let refus = $state("");
  let confirme = $state(false);
  // L'élève ouvert et ce que l'on choisit pour lui.
  let ouverte = $state("");
  let decision = $state<DecisionFinAnnee | "">("");
  let niveau = $state("");
  let serie = $state("");
  let observation = $state("");
  let lecture = 0;
  let minuterie: ReturnType<typeof setTimeout> | undefined;

  const series = $derived(v?.niveaux.find((n) => n.code === niveau)?.series ?? []);
  const complet = $derived(decision !== "" && (decision !== "admis" || !series.length || series.some((s) => s.code === serie)));

  onMount(() => {
    relire();
    return () => clearTimeout(minuterie);
  });

  const vue = () => ({ annee: annee || null, classe: classe || null, groupe, texte: texte.trim() || null });
  async function relire() {
    clearTimeout(minuterie);
    const n = ++lecture;
    charge = true;
    const e = await lire<EcranFinAnnee>("/bureau/fin_annee", { vue: vue() });
    if (n !== lecture) return;
    charge = false;
    if (e) poser(e);
  }
  function poser(e: EcranFinAnnee) {
    v = e;
    annee = e.annee ?? "";
    classe = e.classe ?? "";
    // Une carte vidée disparaît : le moteur a pu revenir à toute la classe.
    groupe = e.cartes.find((c) => c.actif)?.groupe ?? "tous";
  }
  function fermer() {
    ouverte = "";
    confirme = false;
    refus = "";
  }
  function changerCadre() {
    groupe = "tous";
    texte = "";
    fermer();
    relire();
  }
  function changerAnnee() {
    classe = "";
    changerCadre();
  }
  function aller(a: Ailleurs) {
    annee = a.annee;
    classe = a.classe ?? "";
    changerCadre();
  }
  function filtrer(g: GroupeDecisions) {
    groupe = g;
    fermer();
    relire();
  }
  function chercher() {
    clearTimeout(minuterie);
    fermer();
    minuterie = setTimeout(relire, 250);
  }
  function effacer() {
    groupe = "tous";
    texte = "";
    fermer();
    relire();
  }
  function basculer(l: LigneFinAnnee) {
    const deja = ouverte === l.inscription;
    fermer();
    if (!deja) preparer(l);
  }
  function preparer(l: LigneFinAnnee) {
    ouverte = l.inscription;
    decision = l.decision ?? "";
    niveau = l.niveau ?? "";
    serie = l.serie ?? "";
    observation = l.observation ?? "";
  }
  async function agir(chemin: string, corps: object): Promise<boolean> {
    // La réponse d'une lecture encore en route serait plus vieille que l'action.
    clearTimeout(minuterie);
    lecture++;
    charge = false;
    envoi = true;
    refus = "";
    try {
      const e = await moteur.appeler<EcranFinAnnee>(chemin, corps);
      fermer();
      poser(e);
      return true;
    } catch (err) {
      if (finie(err)) sessionFinie();
      else {
        refus = phrase(err);
        relire();
      }
      return false;
    } finally {
      envoi = false;
    }
  }
  async function confirmer() {
    groupe = "tous";
    texte = "";
    if (await agir("/bureau/fin_annee/confirmer", { classe, vues: v?.a_confirmer?.vues ?? [] })) window.scrollTo({ top: 0 });
  }
  // Enregistrer mène au prochain élève à décider, dans l'ordre de la liste.
  async function enregistrer(l: LigneFinAnnee) {
    const lignes = v?.lignes ?? [];
    const rang = lignes.indexOf(l);
    const apres = [...lignes.slice(rang + 1), ...lignes.slice(0, rang)].filter((x) => x.a_decider).map((x) => x.inscription);
    const fait = await agir("/bureau/fin_annee/choisir", {
      vue: vue(),
      classe,
      envoi: {
        inscription: l.inscription,
        decision,
        niveau_suivant: decision === "admis" ? niveau || null : null,
        serie_suivante: decision === "admis" && series.length ? serie || null : null,
        observation: observation.trim() || null,
        version: l.version,
      },
    });
    const suivant = fait && l.a_decider ? v?.lignes.find((x) => x.inscription === apres[0]) : undefined;
    if (!suivant) return;
    preparer(suivant);
    await tick();
    document.querySelector(".fin-eleve .panneau-suivi")?.scrollIntoView({ block: "center" });
  }
</script>

{#if v}
  <header class="bandeau">
    <div>
      <h1>{v.titre}</h1>
      <p><GraduationCap size={17} /><span>{v.resume || v.bloque}</span></p>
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
    <div class="vide"><Info size={34} /><p>{v.bloque}</p></div>
  {:else}
    {#if v.fait}<Fait texte={v.fait} de={v} />{/if}
    {#each v.ailleurs as a (a.phrase)}
      <p class="info absent-savoir"><School size={18} /><span>{a.phrase}</span><button class="secondaire" disabled={envoi} onclick={() => aller(a)}>{a.bouton} <ArrowRight size={16} /></button></p>
    {/each}

    <div class="outils conduite-cadre">
      <ChoixClasse id="classe-fin-annee" classes={v.classes} bind:valeur={classe} change={changerCadre} disabled={envoi} />
      {#if v.a_confirmer && !confirme}
        <button class="principal cloture-bouton" disabled={envoi || charge} onclick={() => { fermer(); confirme = true; }}><Check size={18} /> {v.a_confirmer.appel}</button>
      {/if}
    </div>

    {#if confirme && v.a_confirmer}
      <section class="formulaire cloture-confirmer" aria-label="Confirmer les propositions">
        <header class="entete">
          <span class="pastille-icone"><GraduationCap size={24} /></span>
          <div><h1>{v.a_confirmer.appel} ?</h1><p>{v.resume}</p></div>
        </header>
        <div class="corps">
          <ul class="cloture-savoir">{#each v.a_confirmer.a_savoir as s (s)}<li>{s}</li>{/each}</ul>
          {#if refus}<Refus message={refus} />{/if}
          <div class="panneau-actions">
            <button class="secondaire" disabled={envoi} onclick={fermer}><X size={16} /> Pas maintenant</button>
            <button class="principal" disabled={envoi || charge} onclick={confirmer}><Check size={18} /> {envoi ? "…" : v.a_confirmer.bouton}</button>
          </div>
        </div>
      </section>
    {:else}
      {#if refus && !ouverte}<Refus message={refus} />{/if}
      {#if v.nature}
        <p class="info absent-savoir">
          <Info size={18} /><span>{v.nature}</span>
          {#if v.suite && visibles.includes(v.suite.ecran)}
            <button class="secondaire" onclick={() => ouvrir(v!.suite!.ecran)}>{v.suite.bouton} <ArrowRight size={16} /></button>
          {/if}
        </p>
      {/if}
    {/if}

    {#if v.cartes.length}
      <ul class="cartes-filtre cartes-suivi" aria-label="Filtres">
        {#each v.cartes as c (c.groupe)}
          <li>
            <button class={["carte-filtre", c.ton, c.actif && "actif"]} aria-pressed={c.actif} disabled={envoi} onclick={() => filtrer(c.groupe)}>
              <span class="carte-filtre-tete">
                {#if c.groupe === "tous"}<Users size={17} />{:else if c.groupe === "a_decider"}<CircleHelp size={17} />{:else if c.groupe === "admis"}<GraduationCap size={17} />{:else if c.groupe === "redoublent"}<Repeat size={17} />{:else if c.groupe === "en_attente"}<Hourglass size={17} />{:else}<TriangleAlert size={17} />{/if}
                {c.titre}
              </span>
              <span class="carte-filtre-nombre">{c.nombre}</span>
              <span class="carte-filtre-detail">{c.detail}</span>
            </button>
          </li>
        {/each}
      </ul>
    {/if}

    <section class={["feuille moyennes-eleves", charge && "charge"]}>
      <div class="outils">
        <label class="saisie outil-recherche">
          <Search size={18} />
          <input bind:value={texte} oninput={chercher} placeholder="Chercher un élève" autocomplete="off" aria-label="Chercher un élève" />
        </label>
        {#if v.filtre}<button class="lien effacer" onclick={effacer}><FilterX size={16} /> Effacer</button>{/if}
      </div>
      {#if v.vide}
        <div class="vide-liste">
          {#if texte.trim()}<SearchX size={34} />{:else if v.filtre}<CircleCheck size={34} />{:else}<Users size={34} />{/if}
          <p>{v.vide}</p>
          {#if v.filtre}<button class="secondaire" onclick={effacer}>Toute la classe</button>{/if}
        </div>
      {:else}
        <ul aria-label="Élèves">
          {#each v.lignes as l (l.inscription)}
            <li class="moyennes-eleve fin-eleve" data-eleve={l.nom_affiche}>
              <button class="moyennes-ligne" aria-expanded={ouverte === l.inscription} disabled={envoi} onclick={() => basculer(l)}>
                <span class="moyennes-rang">{l.rang ?? "—"}</span>
                <span class="moyennes-nom">
                  <strong>{l.nom_affiche}</strong>
                  {#each l.signaux as s (s)}<span class="absent-cours a-regler"><TriangleAlert size={14} /> {s}</span>{/each}
                  {#each l.infos as i (i)}<span class="doux">{i}</span>{/each}
                </span>
                {#if l.etat}<span class={["pastille", l.ton, l.a_decider && "fin-proposee"]}>{l.etat}</span>{/if}
                <span class="moyennes-valeur">{l.moyenne ?? "—"}</span>
                <ChevronDown size={18} />
              </button>
              {#if ouverte === l.inscription}
                <div class="panneau-suivi fin-panneau">
                  {#if l.periodes.length}
                    <p class="fin-periodes">{#each l.periodes as p (p.libelle)}<span class="doux">{p.libelle} <strong>{p.moyenne}</strong></span>{/each}</p>
                  {/if}
                  {#if l.modifiable}
                    <div class="fin-choix" role="group" aria-label="Décision">
                      {#each v.choix as c (c.decision)}
                        <button type="button" class={["secondaire", decision === c.decision && "choisie"]} aria-pressed={decision === c.decision} disabled={envoi} onclick={() => (decision = c.decision)}>
                          {#if c.decision === "admis"}<GraduationCap size={17} />{:else if c.decision === "redouble"}<Repeat size={17} />{:else}<Hourglass size={17} />{/if}
                          {c.libelle}
                        </button>
                      {/each}
                    </div>
                    {#if decision === "admis" && v.niveaux.length}
                      <div class="fin-suite">
                        <div>
                          <label for="niveau-suivant">L'an prochain</label>
                          <select id="niveau-suivant" bind:value={niveau} onchange={() => (serie = "")}>
                            {#each v.niveaux as n (n.code)}<option value={n.code}>{n.libelle}</option>{/each}
                          </select>
                        </div>
                        {#if series.length}
                          <div>
                            <label for="serie-suivante">Série</label>
                            <select id="serie-suivante" bind:value={serie}>
                              <option value="" disabled>Choisir la série</option>
                              {#each series as s (s.code)}<option value={s.code}>{s.libelle}</option>{/each}
                            </select>
                          </div>
                        {/if}
                      </div>
                    {/if}
                    <div>
                      <label for="observation-fin">Observation <span class="doux">(facultatif)</span></label>
                      <input id="observation-fin" bind:value={observation} autocomplete="off" placeholder="Avis du conseil" />
                    </div>
                    {#if v.definitif}<p class="absent-cours a-regler"><TriangleAlert size={15} /> {v.definitif}</p>{/if}
                    {#if refus}<Refus message={refus} />{/if}
                  {:else if l.observation}
                    <p>{l.observation}</p>
                  {/if}
                  <div class="panneau-actions">
                    {#if visibles.includes("eleves.fiche") || visibles.includes("eleves.trouver")}
                      <button type="button" class="lien fin-fiche" onclick={() => ouvrir("eleves.fiche", undefined, l.eleve)}><IdCard size={16} /> Fiche</button>
                    {/if}
                    {#if l.modifiable}
                      <button type="button" class="secondaire" disabled={envoi} onclick={fermer}><X size={16} /> Annuler</button>
                      <button type="button" class="principal" disabled={envoi || !complet} onclick={() => enregistrer(l)}><Check size={16} /> {envoi ? "…" : "Enregistrer"}</button>
                    {/if}
                  </div>
                </div>
              {/if}
            </li>
          {/each}
        </ul>
        <footer class="pied-liste"><span class="doux">{v.compte}</span></footer>
      {/if}
    </section>
  {/if}
{/if}
