<script lang="ts">
  // « Saisir des notes » (ECRANS.md § 5.2, B3 D-061) : les cours (donnés par le moteur), puis
  // les évaluations du cours (en créer une en une ligne), puis la feuille : on tape la note,
  // Entrée passe à l'élève suivant ; a = absent, j = absent justifié, d = dispensé. Le moteur
  // juge chaque note (refus ligne à ligne) ; l'écran ne vérifie rien lui-même.
  import { onMount, tick } from "svelte";
  import { moteur, phrase, sessionFinie as finie } from "../lib/moteur";
  import type {
    BilanSaisie,
    CoursANoter,
    CoursDuJour,
    EvaluationDuCours,
    FeuilleDeNotes,
    LigneDeNotes,
    NotesDuCours,
    StatutNote,
  } from "../lib/types";
  import Fait from "../composants/Fait.svelte";
  import Refus from "../composants/Refus.svelte";
  import Avatar from "../composants/Avatar.svelte";
  import NotebookPen from "@lucide/svelte/icons/notebook-pen";
  import ArrowLeft from "@lucide/svelte/icons/arrow-left";
  import CircleCheck from "@lucide/svelte/icons/circle-check";
  import Clock from "@lucide/svelte/icons/clock";
  import Lock from "@lucide/svelte/icons/lock";
  import Plus from "@lucide/svelte/icons/plus";
  import Save from "@lucide/svelte/icons/save";
  import FilePen from "@lucide/svelte/icons/file-pen";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import CalendarDays from "@lucide/svelte/icons/calendar-days";
  import Tag from "@lucide/svelte/icons/tag";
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

  const ETIQUETTES: Record<string, string> = {
    absent: "Absent",
    absent_justifie: "Abs. justifiée",
    dispense: "Dispensé",
  };

  type Saisie = { statut: StatutNote; texte: string; change: boolean };

  let liste = $state<CoursDuJour | null>(null);
  let cours = $state<NotesDuCours | null>(null);
  let feuille = $state<FeuilleDeNotes | null>(null);
  let saisie = $state<Record<string, Saisie>>({});
  let refusLignes = $state<Record<string, string>>({});
  let refus = $state("");
  let fait = $state("");
  let envoi = $state(false);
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
  const changees = $derived(Object.values(saisie).filter((s) => s.change).length);

  onMount(async () => {
    const l = await lire<CoursDuJour>("/bureau/cours_a_noter");
    if (depart) await ouvrirCours(depart);
    else if (l && l.lignes.length === 1) await ouvrirCours(l.lignes[0].attribution);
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

  function depuis(l: LigneDeNotes): Saisie {
    return {
      statut: l.statut,
      texte: l.statut === "notee" ? (l.valeur ?? "") : (ETIQUETTES[l.statut] ?? ""),
      change: false,
    };
  }

  async function ouvrirFeuille(evaluation: string, garder: Record<string, Saisie> = {}) {
    const f = await lire<FeuilleDeNotes>("/bureau/feuille_de_notes", { evaluation });
    if (!f) return;
    feuille = f;
    saisie = Object.fromEntries(f.lignes.map((l) => [l.inscription, garder[l.inscription] ?? depuis(l)]));
    await tick();
    // Une note refusée d'abord : au milieu d'une longue classe, on ne la verrait pas (règle 133).
    const ou = document.querySelector<HTMLInputElement>(".eleve.refusee .note input") ?? document.querySelector<HTMLInputElement>(".note input:not([readonly])");
    ou?.focus();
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
      await ouvrirFeuille(id);
    } catch (err) {
      await erreur(err);
    }
  }

  // Les touches de la feuille : chiffres (la note), a / j / d, Entrée pour descendre.
  function touche(e: KeyboardEvent, l: LigneDeNotes, i: number) {
    const s = saisie[l.inscription];
    const special = (statut: StatutNote) => {
      e.preventDefault();
      saisie[l.inscription] = { statut, texte: ETIQUETTES[statut], change: true };
    };
    if (e.key === "Enter") {
      e.preventDefault();
      document.querySelectorAll<HTMLInputElement>(".note input")[i + 1]?.focus();
    } else if (e.key === "a") special("absent");
    else if (e.key === "j" && l.peut_justifier) special("absent_justifie");
    else if (e.key === "d" && l.peut_dispenser) special("dispense");
    else if (s.statut !== "notee" && s.statut !== "non_saisie") {
      // Une absence affichée : un chiffre la remplace, l'effacement la retire.
      if (/^[0-9]$/.test(e.key)) {
        e.preventDefault();
        saisie[l.inscription] = { statut: "notee", texte: e.key, change: true };
      } else if (e.key === "Backspace" || e.key === "Delete") {
        e.preventDefault();
        saisie[l.inscription] = { statut: "non_saisie", texte: "", change: true };
      } else if (e.key.length === 1) e.preventDefault();
    } else if (e.key.length === 1 && !/[0-9.,]/.test(e.key)) e.preventDefault();
  }

  function tape(l: LigneDeNotes, texte: string) {
    saisie[l.inscription] = { statut: texte.trim() ? "notee" : "non_saisie", texte, change: true };
  }

  function choisir(l: LigneDeNotes, statut: StatutNote) {
    saisie[l.inscription] = { statut, texte: ETIQUETTES[statut] ?? "", change: true };
  }

  async function enregistrer() {
    if (!feuille) return;
    envoi = true;
    refus = "";
    fait = "";
    const lignes = feuille.lignes
      .filter((l) => saisie[l.inscription].change)
      .map((l) => {
        const s = saisie[l.inscription];
        return {
          inscription: l.inscription,
          statut: s.statut,
          valeur: s.statut === "notee" ? s.texte.trim() : null,
          version: l.version,
        };
      });
    try {
      const b = await moteur.appeler<BilanSaisie>("/bureau/evaluation/saisir_notes", {
        evaluation: feuille.evaluation,
        lignes,
      });
      refusLignes = Object.fromEntries(b.refus.map((r) => [r.inscription, r.message]));
      // Les lignes refusées gardent ce qui a été tapé ; les autres se relisent.
      const garder = Object.fromEntries(
        b.refus.map((r) => [r.inscription, saisie[r.inscription]] as const),
      );
      const n = b.enregistrees.length;
      await ouvrirFeuille(feuille.evaluation, garder);
      fait =
        n === 0
          ? ""
          : `${n} note${n > 1 ? "s" : ""} enregistrée${n > 1 ? "s" : ""}.`;
    } catch (err) {
      await erreur(err);
    } finally {
      envoi = false;
    }
  }

  async function revenirAuCours() {
    if (!feuille) return;
    const a = feuille.attribution;
    fait = "";
    refusLignes = {};
    await ouvrirCours(a);
  }

  async function revenirALaListe() {
    cours = null;
    feuille = null;
    liste = await lire<CoursDuJour>("/bureau/cours_a_noter");
  }
</script>

{#if feuille}
  <header class="bandeau">
    <div>
      <h1>{feuille.titre}</h1>
      <p class="puces">
        <span class="puce"><Tag size={15} />{feuille.type_evaluation}</span>
        <span class="puce"><CalendarRange size={15} />{feuille.periode}</span>
        <span class="puce"><CalendarDays size={15} />{feuille.date}</span>
        <span class="puce">sur {feuille.note_sur}</span>
        {#if feuille.libelle}<span class="puce libre">{feuille.libelle}</span>{/if}
        {#if !feuille.compte_dans_moyenne}<span class="puce libre">ne compte pas dans la moyenne</span>{/if}
      </p>
    </div>
    <button class="retour" onclick={revenirAuCours}><ArrowLeft size={17} /><span>Les évaluations</span></button>
  </header>
  {#if fait}<Fait texte={fait} de={fait} />{/if}
  {#if refus}<Refus message={refus} />{/if}
  {#if feuille.fermee}
    <p class="info"><Lock size={18} /><span>{feuille.fermee}</span></p>
  {/if}
  <section class="feuille">
    <div class="feuille-tete">
      <NotebookPen size={18} />
      <span>{feuille.compte}</span>
      {#if feuille.ouverte}
        <span class="etiquette-douce">Entrée : élève suivant · a : absent · j : justifié · d : dispensé</span>
      {/if}
    </div>
    <ul class="eleves">
      {#each feuille.lignes as l, i (l.inscription)}
        <li
          class={["eleve", refusLignes[l.inscription] && "refusee", saisie[l.inscription]?.change && "changee"]}
          data-eleve={l.nom_affiche}
        >
          <Avatar nom={l.nom_affiche} />
          <span class="nom-eleve">
            {l.nom_affiche}
            {#if refusLignes[l.inscription]}<small class="refus-ligne">{refusLignes[l.inscription]}</small>{/if}
          </span>
          <span class="saisie-note">
            {#if feuille.ouverte}
              <span class="raccourcis">
                <button class={[saisie[l.inscription]?.statut === "absent" && "choisi"]} onclick={() => choisir(l, "absent")}>Abs</button>
                {#if l.peut_justifier}<button class={[saisie[l.inscription]?.statut === "absent_justifie" && "choisi"]} onclick={() => choisir(l, "absent_justifie")}>Just.</button>{/if}
                {#if l.peut_dispenser}<button class={[saisie[l.inscription]?.statut === "dispense" && "choisi"]} onclick={() => choisir(l, "dispense")}>Disp.</button>{/if}
              </span>
            {/if}
            <label class={["note", saisie[l.inscription]?.statut !== "notee" && saisie[l.inscription]?.statut !== "non_saisie" && "speciale"]}>
              <span class="cache">Note de {l.nom_affiche}</span>
              <input
                inputmode="decimal"
                autocomplete="off"
                readonly={!feuille.ouverte}
                value={saisie[l.inscription]?.texte ?? ""}
                oninput={(e) => tape(l, e.currentTarget.value)}
                onkeydown={(e) => touche(e, l, i)}
              />
              <span class="sur">/ {feuille.note_sur}</span>
            </label>
          </span>
        </li>
      {/each}
    </ul>
    {#if feuille.ouverte}
      <div class="barre-envoi">
        <span class="doux">
          {changees === 0 ? "Rien de changé." : `${changees} ligne${changees > 1 ? "s" : ""} à enregistrer.`}
        </span>
        <button class="principal" disabled={envoi || changees === 0} onclick={enregistrer}>
          <Save size={19} /><span>{envoi ? "Un instant…" : `Enregistrer (${changees})`}</span>
        </button>
      </div>
    {/if}
  </section>
{:else if cours}
  <header class="bandeau">
    <div>
      <h1>{cours.titre}</h1>
      <p><NotebookPen size={17} /><span>Saisir des notes</span></p>
    </div>
    {#if liste && liste.lignes.length > 1}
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
            <button class="evaluation" onclick={() => ouvrirFeuille(ev.evaluation)} data-evaluation={ev.titre}>
              <span class="icone-carte">{#if ev.ouverte}<FilePen size={20} />{:else}<Lock size={20} />{/if}</span>
              <span class="ev-texte">
                <span class="ev-titre">
                  <span class="etiquette-type">{ev.type_evaluation}</span>
                  du {ev.date}{#if ev.libelle}{` · ${ev.libelle}`}{/if}
                </span>
                <span class="doux">
                  sur {ev.note_sur}{#if !ev.compte_dans_moyenne} · ne compte pas dans la moyenne{/if}{#if !ev.ouverte} · période clôturée{/if}
                </span>
              </span>
              <span class={["pastille", ev.complete ? "bon" : "attention"]}>
                {#if ev.complete}<CircleCheck size={14} />{:else}<Clock size={14} />{/if}{ev.compte}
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
  {#if liste.lignes.length === 0}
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
