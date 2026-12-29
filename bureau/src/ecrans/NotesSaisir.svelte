<script lang="ts">
  // « Saisir des notes » (ECRANS.md § 5.2, B3 D-061) : les cours (donnés par le moteur), puis
  // les évaluations du cours (en créer une en une ligne), puis la feuille (`FeuilleNotes`). Les
  // épreuves d'examen blanc qu'on lui a données à corriger viennent en premier (D-105).
  import { onMount } from "svelte";
  import { moteur, phrase, sessionFinie as finie } from "../lib/moteur";
  import type {
    CoursANoter,
    CoursDuJour,
    EvaluationDuCours,
    NotesDuCours,
  } from "../lib/types";
  import FeuilleNotes from "../composants/FeuilleNotes.svelte";
  import Refus from "../composants/Refus.svelte";
  import NotebookPen from "@lucide/svelte/icons/notebook-pen";
  import ArrowLeft from "@lucide/svelte/icons/arrow-left";
  import CircleCheck from "@lucide/svelte/icons/circle-check";
  import Clock from "@lucide/svelte/icons/clock";
  import Lock from "@lucide/svelte/icons/lock";
  import Plus from "@lucide/svelte/icons/plus";
  import FilePen from "@lucide/svelte/icons/file-pen";
  import GraduationCap from "@lucide/svelte/icons/graduation-cap";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import CalendarRange from "@lucide/svelte/icons/calendar-range";

  let {
    lire,
    sessionFinie,
    depart,
  }: {
    lire: <T>(chemin: string, corps?: object) => Promise<T | null>;
    sessionFinie: () => void;
    /** Le cours à ouvrir tout de suite (depuis « Moyennes de la classe »). */
    depart?: string;
  } = $props();

  let liste = $state<CoursDuJour | null>(null);
  let cours = $state<NotesDuCours | null>(null);
  /** L'évaluation dont la feuille est ouverte. */
  let feuille = $state<string | null>(null);
  let refus = $state("");
  // La ligne de création.
  let type = $state("");
  let periode = $state("");
  let date = $state("");
  let sur = $state("");
  let libelle = $state("");

  const groupes = $derived(
    (liste?.lignes ?? []).reduce<{ classe: string; cours: CoursANoter[] }[]>((g, c) => {
      const dernier = g.at(-1);
      if (dernier && dernier.classe === c.classe_nom) dernier.cours.push(c);
      else g.push({ classe: c.classe_nom, cours: [c] });
      return g;
    }, []),
  );
  // La période choisie (donnée par le moteur) borne la date ; l'écran ne calcule rien.
  const choisie = $derived(cours?.periodes.find((p) => p.libelle === periode));
  // Les évaluations du cours, regroupées par période (le moteur les donne déjà dans l'ordre).
  const parPeriode = $derived(
    (cours?.evaluations ?? []).reduce<{ periode: string; evaluations: EvaluationDuCours[] }[]>(
      (g, ev) => {
        const dernier = g.at(-1);
        if (dernier && dernier.periode === ev.periode) dernier.evaluations.push(ev);
        else g.push({ periode: ev.periode, evaluations: [ev] });
        return g;
      },
      [],
    ),
  );

  onMount(async () => {
    const l = await lire<CoursDuJour>("/bureau/cours_a_noter");
    if (depart) await ouvrirCours(depart);
    else if (l && l.lignes.length === 1 && l.examens.length === 0) await ouvrirCours(l.lignes[0].attribution);
    liste = l;
  });

  async function erreur(e: unknown) {
    if (finie(e)) sessionFinie();
    else refus = phrase(e);
  }

  async function ouvrirCours(attribution: string) {
    refus = "";
    feuille = null;
    const c = await lire<NotesDuCours>("/bureau/notes_du_cours", { attribution });
    if (!c) return;
    cours = c;
    type = c.types[0]?.code ?? "";
    periode = c.periode_proposee ?? "";
    date = c.date_proposee;
    sur = c.note_sur_proposee;
    libelle = "";
  }

  function changerPeriode() {
    if (choisie) date = choisie.date_proposee;
  }

  async function creer(e: SubmitEvent) {
    e.preventDefault();
    if (!cours) return;
    refus = "";
    const t = cours.types.find((x) => x.code === type);
    try {
      const id = await moteur.appeler<string>("/bureau/evaluation/creer_evaluation", {
        demande: {
          attribution: cours.attribution,
          type_evaluation: type,
          libelle: libelle.trim() || t?.libelle || type,
          date,
          note_sur: sur,
          compte_dans_moyenne: true,
        },
      });
      feuille = id;
    } catch (err) {
      await erreur(err);
    }
  }

  async function revenir() {
    if (cours) await ouvrirCours(cours.attribution);
    else await revenirALaListe();
  }

  async function revenirALaListe() {
    cours = null;
    feuille = null;
    liste = await lire<CoursDuJour>("/bureau/cours_a_noter");
  }
</script>

{#if feuille}
  {#key feuille}
    <FeuilleNotes evaluation={feuille} retour={cours ? "Les évaluations" : "Les cours"} fermer={revenir} {lire} {sessionFinie} />
  {/key}
{:else if cours}
  <header class="bandeau">
    <div>
      <h1>{cours.titre}</h1>
      <p><NotebookPen size={17} /><span>Saisir des notes</span></p>
    </div>
    {#if liste && liste.lignes.length + liste.examens.length > 1}
      <button class="retour" onclick={revenirALaListe}><ArrowLeft size={17} /><span>Les cours</span></button>
    {/if}
  </header>
  {#if refus}<Refus message={refus} />{/if}

  {#if cours.creation_impossible}
    <p class="info"><Lock size={18} /><span>{cours.creation_impossible}</span></p>
  {:else}
    <form class="creation" onsubmit={creer} aria-label="Nouvelle évaluation">
      <span class="creation-titre"><Plus size={18} /> Nouvelle évaluation</span>
      <label>
        <span>Période</span>
        <select bind:value={periode} onchange={changerPeriode}>
          {#each cours.periodes as p (p.libelle)}
            <option value={p.libelle} disabled={!p.ouverte}>{p.libelle}{p.ouverte ? "" : " · clôturée"}</option>
          {/each}
        </select>
      </label>
      <label>
        <span>Type</span>
        <select bind:value={type}>
          {#each cours.types as t (t.code)}<option value={t.code}>{t.libelle}</option>{/each}
        </select>
      </label>
      <label><span>Date</span><input type="date" bind:value={date} min={choisie?.du} max={choisie?.au} /></label>
      <label class="court"><span>Sur</span><input bind:value={sur} inputmode="decimal" /></label>
      <label class="large">
        <span>Libellé (facultatif)</span>
        <input bind:value={libelle} placeholder={cours.types.find((t) => t.code === type)?.libelle ?? ""} />
      </label>
      <button class="principal" type="submit">Créer et saisir</button>
      {#if choisie}<small class="aide-creation">{choisie.libelle} : {choisie.dates}</small>{/if}
    </form>
  {/if}

  {#if cours.evaluations.length === 0}
    <div class="vide"><NotebookPen size={40} /><p>Pas encore d'évaluation dans ce cours.</p></div>
  {:else}
    {#each parPeriode as g (g.periode)}
      <h2 class="groupe"><CalendarRange size={17} />{g.periode}</h2>
      <ul class="evaluations">
        {#each g.evaluations as ev (ev.evaluation)}
          <li>
            <button class="evaluation" onclick={() => (feuille = ev.evaluation)} data-evaluation={ev.titre}>
              <span class="icone-carte">{#if ev.ouverte}<FilePen size={20} />{:else}<Lock size={20} />{/if}</span>
              <span class="ev-texte">
                <span class="ev-titre">
                  <span class="etiquette-type">{ev.type_evaluation}</span>
                  du {ev.date}{#if ev.libelle}{` · ${ev.libelle}`}{/if}
                </span>
                <span class="doux">
                  sur {ev.note_sur}{ev.compte_dans_moyenne ? "" : " · ne compte pas dans la moyenne"}{ev.fermee ? ` · ${ev.fermee}` : ""}
                </span>
              </span>
              <span class={["pastille", ev.complete ? "bon" : ev.ouverte ? "attention" : "neutre"]}>
                {#if ev.complete}<CircleCheck size={14} />{:else if ev.ouverte}<Clock size={14} />{/if}{ev.compte}
              </span>
              <ChevronRight size={18} />
            </button>
          </li>
        {/each}
      </ul>
    {/each}
  {/if}
{:else if liste}
  <header class="bandeau">
    <div>
      <h1>Saisir des notes</h1>
      <p><NotebookPen size={17} /><span>{liste.resume}</span></p>
    </div>
  </header>
  {#if refus}<Refus message={refus} />{/if}
  {#if liste.examens.length}
    <h2 class="groupe"><GraduationCap size={17} /> Examens blancs à corriger</h2>
    <ul class="evaluations">
      {#each liste.examens as x (x.evaluation)}
        <li>
          <button class="evaluation" onclick={() => (feuille = x.evaluation)} data-examen={x.titre}>
            <span class="icone-carte"><FilePen size={20} /></span>
            <span class="ev-texte"><span class="ev-titre">{x.titre}</span><span class="doux">{x.detail}</span></span>
            <span class={["pastille", x.complete ? "bon" : "attention"]}>
              {#if x.complete}<CircleCheck size={14} />{:else}<Clock size={14} />{/if}{x.compte}
            </span>
            <ChevronRight size={18} />
          </button>
        </li>
      {/each}
    </ul>
  {/if}
  {#if liste.lignes.length === 0 && liste.examens.length === 0}
    <div class="vide"><CircleCheck size={40} /><p>{liste.resume}</p></div>
  {:else}
    {#each groupes as g (g.classe)}
      <h2 class="groupe">{g.classe}</h2>
      <div class="classes">
        {#each g.cours as c (c.attribution)}
          <button
            class={["classe-tuile", c.notes_a_saisir > 0 && "a-faire"]}
            onclick={() => ouvrirCours(c.attribution)}
            data-cours={`${c.classe_nom} ${c.matiere}`}
          >
            <span class="icone-carte"><NotebookPen size={22} /></span>
            <span class="classe-nom">{c.matiere}</span>
            <span class={["pastille", c.notes_a_saisir > 0 ? "attention" : "bon"]}>
              {#if c.notes_a_saisir > 0}<Clock size={14} />{:else}<CircleCheck size={14} />{/if}{c.phrase}
            </span>
          </button>
        {/each}
      </div>
    {/each}
  {/if}
{:else}
  <div class="cartes">
    {#each [1, 2, 3] as i (i)}<div class="carte squelette"></div>{/each}
  </div>
{/if}
