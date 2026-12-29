<script lang="ts">
  // « Examens blancs » (B45, D-105) : préparer un examen (niveau, dates, épreuves), le lancer,
  // suivre les notes, publier. Les notes se tapent sur la feuille ordinaire (`FeuilleNotes`). Le
  // moteur dit tout : ce qui manque, ce que chaque geste fait, qui peut ouvrir quelle feuille.
  import { onMount, tick } from "svelte";
  import { moteur, phrase, sessionFinie as finie } from "../lib/moteur";
  import { couleurMatiere } from "../lib/matieres";
  import type { CarteSession, EcranExamens, Empechement, EpreuveDite, GesteExamen, ListeAAfficher, OngletExamen } from "../lib/types";
  import ChoixClasse from "../composants/ChoixClasse.svelte";
  import Fait from "../composants/Fait.svelte";
  import Fenetre from "../composants/Fenetre.svelte";
  import FeuilleNotes from "../composants/FeuilleNotes.svelte";
  import JaugeDe from "../composants/Jauge.svelte";
  import Onglets from "../composants/Onglets.svelte";
  import Refus from "../composants/Refus.svelte";
  import ArrowLeft from "@lucide/svelte/icons/arrow-left";
  import ArrowRight from "@lucide/svelte/icons/arrow-right";
  import BookOpen from "@lucide/svelte/icons/book-open";
  import CalendarDays from "@lucide/svelte/icons/calendar-days";
  import CalendarOff from "@lucide/svelte/icons/calendar-off";
  import CalendarRange from "@lucide/svelte/icons/calendar-range";
  import ChartColumn from "@lucide/svelte/icons/chart-column";
  import Check from "@lucide/svelte/icons/check";
  import ChevronLeft from "@lucide/svelte/icons/chevron-left";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import CircleCheck from "@lucide/svelte/icons/circle-check";
  import ClipboardList from "@lucide/svelte/icons/clipboard-list";
  import Clock from "@lucide/svelte/icons/clock";
  import FilterX from "@lucide/svelte/icons/filter-x";
  import GraduationCap from "@lucide/svelte/icons/graduation-cap";
  import Hash from "@lucide/svelte/icons/hash";
  import Hourglass from "@lucide/svelte/icons/hourglass";
  import Info from "@lucide/svelte/icons/info";
  import Lock from "@lucide/svelte/icons/lock";
  import NotebookPen from "@lucide/svelte/icons/notebook-pen";
  import Pencil from "@lucide/svelte/icons/pencil";
  import PenLine from "@lucide/svelte/icons/pen-line";
  import Plus from "@lucide/svelte/icons/plus";
  import Printer from "@lucide/svelte/icons/printer";
  import Rocket from "@lucide/svelte/icons/rocket";
  import Search from "@lucide/svelte/icons/search";
  import SearchX from "@lucide/svelte/icons/search-x";
  import Send from "@lucide/svelte/icons/send";
  import Trash2 from "@lucide/svelte/icons/trash-2";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import Undo2 from "@lucide/svelte/icons/undo-2";
  import UserRound from "@lucide/svelte/icons/user-round";
  import Users from "@lucide/svelte/icons/users";
  import X from "@lucide/svelte/icons/x";

  let {
    lire,
    sessionFinie,
    ouvrir,
    visibles,
  }: {
    lire: <T>(chemin: string, corps?: object) => Promise<T | null>;
    sessionFinie: () => void;
    ouvrir: (ecran: string, inscription?: string, choisi?: string) => void;
    visibles: string[];
  } = $props();

  type Etape = "lancer" | "revenir" | "publier" | "rouvrir";
  type Panneau = "" | "examen" | "epreuve" | "retirer-epreuve" | "retirer" | Etape;

  let v = $state<EcranExamens | null>(null);
  let session = $state<string | null>(null);
  let onglet = $state<OngletExamen | null>(null);
  let texte = $state("");
  let classe = $state("");
  let page = $state(1);
  /** L'évaluation dont la feuille de notes est ouverte. */
  let feuille = $state<string | null>(null);
  let aImprimer = $state<ListeAAfficher | null>(null);

  let panneau = $state<Panneau>("");
  let refus = $state("");
  let envoi = $state(false);
  let charge = $state(false);
  let lecture = 0;
  let minuterie: ReturnType<typeof setTimeout> | undefined;

  // La fiche de l'examen.
  let modifie = $state(false);
  let qui = $state("");
  let nom = $state("");
  let nomTouche = $state(false);
  let du = $state("");
  let au = $state("");
  let compte = $state(false);
  let programme = $state(true);
  // La fiche de l'épreuve.
  let epreuve = $state<EpreuveDite | null>(null);
  let matiere = $state("");
  let jour = $state("");
  let debut = $state("");
  let fin = $state("");
  let coefficient = $state("");
  let sur = $state("");
  let correcteur = $state("");

  const o = $derived(v?.ouverte ?? null);
  const cle = (p: { niveau: string; serie: string | null }) => `${p.niveau}|${p.serie ?? ""}`;
  const choisi = $derived(v?.pour_qui.find((p) => cle(p) === qui));
  const niveaux = $derived(
    (v?.pour_qui ?? []).reduce<{ groupe: string; choix: EcranExamens["pour_qui"] }[]>((g, p) => {
      if (g.at(-1)?.groupe === p.groupe) g.at(-1)!.choix.push(p);
      else g.push({ groupe: p.groupe, choix: [p] });
      return g;
    }, []),
  );
  const vue = () => ({ annee: v?.annee ?? null, session, onglet, classe: classe || null, texte: texte.trim() || null, page });

  onMount(relire);

  function poser(e: EcranExamens) {
    v = e;
    session = e.ouverte?.carte.session ?? null;
    onglet = e.ouverte?.onglet ?? null;
    classe = e.ouverte?.resultats?.classe ?? "";
    page = e.ouverte?.resultats?.page ?? 1;
  }
  async function relire() {
    const n = ++lecture;
    charge = true;
    const e = await lire<EcranExamens>("/bureau/examens_blancs", { vue: vue() });
    if (n !== lecture) return;
    charge = false;
    if (e) poser(e);
  }
  function fermer() {
    panneau = "";
    refus = "";
    epreuve = null;
  }
  async function montrer(p: Panneau, cible?: string) {
    refus = "";
    panneau = p;
    await tick();
    document.querySelector<HTMLElement>(cible ?? ".examens-confirmer .principal")?.focus();
  }
  function neuf() {
    fermer();
    texte = "";
    classe = "";
    page = 1;
    onglet = null;
  }
  async function entrer(c: CarteSession) {
    neuf();
    session = c.session;
    await relire();
    window.scrollTo({ top: 0 });
  }
  async function sortir() {
    neuf();
    session = null;
    await relire();
  }
  function changerAnnee(a: string) {
    neuf();
    session = null;
    if (v) v.annee = a;
    relire();
  }
  function changerOnglet(x: OngletExamen) {
    fermer();
    onglet = x;
    relire();
  }
  function chercher() {
    clearTimeout(minuterie);
    page = 1;
    minuterie = setTimeout(relire, 250);
  }
  function effacer() {
    texte = "";
    classe = "";
    page = 1;
    relire();
  }
  function allerPage(p: number) {
    page = p;
    relire();
  }

  async function agir(chemin: string, corps: object) {
    lecture++;
    charge = false;
    envoi = true;
    refus = "";
    try {
      const e = await moteur.appeler<EcranExamens>(chemin, { vue: { annee: v?.annee ?? null }, ...corps });
      neuf();
      poser(e);
      window.scrollTo({ top: 0 });
    } catch (err) {
      if (finie(err)) sessionFinie();
      else {
        refus = phrase(err);
        // Ce qui a changé entre-temps se montre sous le refus ; la saisie reste.
        relire();
      }
    } finally {
      envoi = false;
    }
  }

  // --- L'examen : le créer, le modifier, le retirer ---
  function prendreNiveau() {
    if (!modifie && !nomTouche) nom = choisi?.nom_propose ?? "";
    if (!choisi?.peut_compter) compte = false;
  }
  function creer() {
    fermer();
    modifie = false;
    nomTouche = false;
    qui = v?.pour_qui.length === 1 ? cle(v.pour_qui[0]) : "";
    nom = "";
    du = au = "";
    compte = false;
    programme = true;
    prendreNiveau();
    montrer("examen", qui ? "#examen-du" : "#examen-qui");
  }
  function modifier() {
    const f = o?.fiche;
    if (!f) return;
    fermer();
    modifie = true;
    qui = cle(f);
    nom = f.libelle;
    du = f.date_debut;
    au = f.date_fin;
    compte = f.compte_dans_moyennes;
    montrer("examen", "#examen-nom");
  }
  function enregistrerExamen() {
    const f = o?.fiche;
    const demande = {
      annee: v?.annee,
      libelle: nom,
      niveau: choisi?.niveau ?? f?.niveau,
      serie: choisi?.serie ?? null,
      date_debut: du,
      date_fin: au,
      compte_dans_moyennes: compte,
    };
    if (modifie) agir("/bureau/examens_blancs/modifier", { session: o?.carte.session, version: o?.carte.version, demande });
    else agir("/bureau/examens_blancs/creer", { demande, programme });
  }

  // --- Les épreuves ---
  function prendreMatiere() {
    if (!epreuve) coefficient = o?.matieres.find((m) => m.code === matiere)?.coefficient ?? "";
  }
  function ouvrirEpreuve(e: EpreuveDite | null) {
    fermer();
    epreuve = e;
    matiere = e?.fiche.matiere ?? o?.matieres.find((m) => !m.posee)?.code ?? "";
    coefficient = e?.fiche.coefficient ?? "";
    sur = e?.fiche.note_sur ?? o?.bareme ?? "";
    jour = e?.fiche.date ?? o?.fiche?.date_debut ?? "";
    debut = e?.fiche.heure_debut ?? "";
    fin = e?.fiche.heure_fin ?? "";
    correcteur = e?.fiche.correcteur ?? "";
    prendreMatiere();
    montrer("epreuve", e ? "#epreuve-jour" : "#epreuve-matiere");
  }
  const heureEnvoyee = (h: string) => (h ? `${h.slice(0, 5)}:00.0` : null);
  // La version suit l'écran relu après un refus : corriger puis renvoyer suffit.
  const epreuveLue = () => o?.jours.flatMap((j) => j.epreuves).find((e) => e.epreuve === epreuve?.epreuve) ?? epreuve;
  const enregistrerEpreuve = () =>
    agir("/bureau/examens_blancs/epreuve", {
      session: o?.carte.session,
      modifie: epreuve ? { epreuve: epreuve.epreuve, version: epreuveLue()?.version } : null,
      demande: {
        matiere,
        coefficient: coefficient || null,
        date: jour,
        heure_debut: heureEnvoyee(debut),
        heure_fin: heureEnvoyee(fin),
        note_sur: sur || null,
        correcteur: correcteur || null,
      },
    });

  const avancer = (etape: Etape) => agir("/bureau/examens_blancs/avancer", { session: o?.carte.session, version: o?.carte.version, etape });

  // --- La liste à afficher ---
  async function imprimer() {
    refus = "";
    try {
      aImprimer = await moteur.appeler<ListeAAfficher>("/bureau/examens_blancs/liste", { session: o?.carte.session, classe: classe || null });
      await tick();
      // Selon le poste, l'impression rend la main avant d'avoir lu la page : la liste reste.
      window.print();
    } catch (err) {
      if (finie(err)) sessionFinie();
      else refus = phrase(err);
    }
  }
</script>

{#snippet boutons(libelle: string, bloque = false, danger = false)}
  {#if refus}<Refus message={refus} />{/if}
  <div class="panneau-actions">
    <button type="button" class="secondaire" disabled={envoi} onclick={fermer}><X size={16} /> Annuler</button>
    <button class={["principal", danger && "danger"]} disabled={envoi || bloque}><Check size={18} /> {envoi ? "…" : libelle}</button>
  </div>
{/snippet}

{#snippet confirmer(g: GesteExamen, faire: () => void, danger = false)}
  <form class="annee-bloc examens-confirmer annee-panneau" onsubmit={(ev) => { ev.preventDefault(); faire(); }}>
    <h3>{g.question}</h3>
    {#if g.attention}<p class="annee-alerte"><TriangleAlert size={17} /> <span>{g.attention}</span></p>{/if}
    {#if g.detail}<p>{g.detail}</p>{/if}
    {@render boutons(g.bouton, false, danger)}
  </form>
{/snippet}

{#snippet obstacle(x: Empechement)}
  <li>
    <TriangleAlert size={18} />
    <span>{x.phrase}{#if x.details.length}<small class="examens-manques">{x.details.join(" ; ")}</small>{/if}</span>
    {#if x.bouton && visibles.includes(x.ecran)}<button type="button" class="secondaire" onclick={() => ouvrir(x.ecran, undefined, x.ecran === "edt.construire" ? "enseignants" : undefined)}>{x.bouton} <ArrowRight size={16} /></button>{/if}
  </li>
{/snippet}

{#snippet formExamen()}
  <Fenetre fermer={fermer}>
    <form class="formulaire cloture-confirmer annee-panneau" onsubmit={(ev) => { ev.preventDefault(); enregistrerExamen(); }}>
      <header class="entete">
        <span class="pastille-icone"><GraduationCap size={24} /></span>
        <div>
          <h1>{modifie ? "Modifier l'examen blanc" : "Créer un examen blanc"}</h1>
          <p>{modifie ? "Si les dates bougent, les épreuves suivent." : "Pour toutes les classes d'un niveau. Rien n'est lancé tout de suite."}</p>
        </div>
      </header>
      <div class="corps">
        <div>
          <label class="etiquette" for="examen-qui">Pour qui ?</label>
          <span class="saisie">
            <Users size={18} />
            <select id="examen-qui" bind:value={qui} onchange={prendreNiveau} disabled={!!(modifie && o?.fiche?.niveau_fixe)}>
              {#if !qui}<option value="">Choisir le niveau</option>{/if}
              {#each niveaux as g (g.groupe)}
                <optgroup label={g.groupe}>
                  {#each g.choix as p (cle(p))}<option value={cle(p)}>{p.libelle} · {p.classes}</option>{/each}
                </optgroup>
              {/each}
            </select>
          </span>
          {#if modifie && o?.fiche?.niveau_fixe}<span class="aide-champ">{o.fiche.niveau_fixe}</span>{/if}
        </div>
        <div>
          <label class="etiquette" for="examen-nom">Son nom</label>
          <span class="saisie"><PenLine size={18} /><input id="examen-nom" bind:value={nom} oninput={() => (nomTouche = true)} placeholder="Par exemple : BEPC blanc n°1" autocomplete="off" /></span>
        </div>
        <div>
          <div class="annee-champs">
            <span>
              <label class="etiquette" for="examen-du">Du</label>
              <span class="saisie"><CalendarDays size={18} /><input id="examen-du" type="date" bind:value={du} min={choisi?.du} max={choisi?.au} onchange={() => (au ||= du)} /></span>
            </span>
            <span>
              <label class="etiquette" for="examen-au">Au</label>
              <span class="saisie"><CalendarDays size={18} /><input id="examen-au" type="date" bind:value={au} min={du || choisi?.du} max={choisi?.au} /></span>
            </span>
          </div>
          {#if choisi}<span class="aide-champ">{choisi.dates}</span>{/if}
        </div>
        <div>
          <div class="annee-modes" role="group" aria-label="Compte dans les moyennes ?">
            <button type="button" class={["annee-mode", !compte && "choisie"]} aria-pressed={!compte} onclick={() => (compte = false)}><strong>Pour s'entraîner</strong>Un classement à part ; les moyennes ne bougent pas.</button>
            <button type="button" class={["annee-mode", compte && "choisie"]} aria-pressed={compte} disabled={!choisi?.peut_compter} onclick={() => (compte = true)}><strong>Compte dans les moyennes</strong>Chaque épreuve compte aussi dans la moyenne de sa matière.</button>
          </div>
          {#if choisi?.pourquoi}
            <span class="aide-champ">{choisi.pourquoi}</span>
          {/if}
        </div>
        {#if !modifie}
          <label class="case"><input type="checkbox" bind:checked={programme} /> Mettre une épreuve pour chaque matière du programme</label>
        {/if}
        {@render boutons(modifie ? "Enregistrer" : "Créer l'examen", !qui || !nom.trim() || !du || !au)}
      </div>
    </form>
  </Fenetre>
{/snippet}

{#snippet formEpreuve()}
  <Fenetre fermer={fermer}>
    <form class="formulaire cloture-confirmer annee-panneau" onsubmit={(ev) => { ev.preventDefault(); enregistrerEpreuve(); }}>
      <header class="entete">
        <span class="pastille-icone"><BookOpen size={24} /></span>
        <div><h1>{epreuve ? `Épreuve de ${epreuve.matiere}` : "Ajouter une épreuve"}</h1><p>La même épreuve pour toutes les classes du niveau.</p></div>
      </header>
      <div class="corps">
        <div class="annee-champs">
          <span>
            <label class="etiquette" for="epreuve-matiere">Matière</label>
            <span class="saisie"><BookOpen size={18} />
              <select id="epreuve-matiere" bind:value={matiere} onchange={prendreMatiere}>
                {#each o?.matieres.filter((m) => !m.posee || m.code === epreuve?.fiche.matiere) ?? [] as m (m.code)}<option value={m.code}>{m.libelle}</option>{/each}
              </select>
            </span>
          </span>
          <span>
            <label class="etiquette" for="epreuve-jour">Jour</label>
            <span class="saisie"><CalendarDays size={18} /><input id="epreuve-jour" type="date" bind:value={jour} min={o?.fiche?.date_debut} max={o?.fiche?.date_fin} /></span>
          </span>
          <span>
            <label class="etiquette" for="epreuve-debut">De <span class="doux">(facultatif)</span></label>
            <span class="saisie"><Clock size={18} /><input id="epreuve-debut" type="time" bind:value={debut} /></span>
          </span>
          <span>
            <label class="etiquette" for="epreuve-fin">À <span class="doux">(facultatif)</span></label>
            <span class="saisie"><Clock size={18} /><input id="epreuve-fin" type="time" bind:value={fin} /></span>
          </span>
          <span>
            <label class="etiquette" for="epreuve-coefficient">Coefficient</label>
            <span class="saisie"><Hash size={18} /><input id="epreuve-coefficient" inputmode="decimal" bind:value={coefficient} autocomplete="off" /></span>
          </span>
          <span>
            <label class="etiquette" for="epreuve-sur">Notée sur</label>
            <span class="saisie"><Hash size={18} /><input id="epreuve-sur" inputmode="decimal" bind:value={sur} autocomplete="off" /></span>
          </span>
        </div>
        <div>
          <label class="etiquette" for="epreuve-correcteur">Qui corrige ?</label>
          <span class="saisie"><UserRound size={18} />
            <select id="epreuve-correcteur" bind:value={correcteur}>
              <option value="">L'enseignant de chaque classe</option>
              {#each o?.correcteurs ?? [] as c (c.enseignant)}<option value={c.enseignant}>{c.libelle}</option>{/each}
            </select>
          </span>
          <span class="aide-champ">Un seul correcteur, il note toutes les classes ; les autres lisent sa feuille.</span>
        </div>
        {@render boutons(epreuve ? "Enregistrer" : "Ajouter cette épreuve", !matiere || !jour)}
      </div>
    </form>
  </Fenetre>
{/snippet}

{#snippet lesEpreuves()}
  {#if o?.jours.length}
    <ul class="annee-bloc examens-jours" aria-label="Épreuves">
      {#each o.jours as j (j.jour)}
        <li>
          <div class="examens-jour">
            <strong>{j.jour}</strong>
            {#if j.ferme}<span class="annee-alerte"><CalendarOff size={15} /> {j.ferme}</span>{/if}
          </div>
          <ul>
            {#each j.epreuves as e (e.epreuve)}
              <li data-epreuve={e.matiere}>
                {#if panneau === "retirer-epreuve" && epreuve?.epreuve === e.epreuve}
                  <form class="annee-retirer annee-panneau" onsubmit={(ev) => { ev.preventDefault(); agir("/bureau/examens_blancs/retirer_epreuve", { session: o?.carte.session, epreuve: e.epreuve }); }}>
                    <p>Retirer l'épreuve de <strong>{e.matiere}</strong> ?</p>
                    {@render boutons("Retirer l'épreuve", false, true)}
                  </form>
                {:else}
                  <div class={["examens-epreuve", couleurMatiere(e.matiere)]}>
                    <span class="ev-texte">
                      <span class="ev-titre">{e.matiere} <span class="doux">{e.heures}</span></span>
                      <span class="doux">{e.detail} · {e.par}</span>
                      {#if e.signal}<span class="annee-alerte"><TriangleAlert size={15} /> {e.signal}</span>{/if}
                    </span>
                    {#if o?.fiche}
                      <button class="lien" disabled={envoi} onclick={() => ouvrirEpreuve(e)} aria-label={`Modifier l'épreuve : ${e.matiere}`}><Pencil size={15} /> Modifier</button>
                      <button class="lien danger" disabled={envoi} onclick={() => { fermer(); epreuve = e; montrer("retirer-epreuve", ".annee-retirer .principal"); }} aria-label={`Retirer l'épreuve : ${e.matiere}`}><Trash2 size={15} /> Retirer</button>
                    {/if}
                  </div>
                {/if}
              </li>
            {/each}
          </ul>
        </li>
      {/each}
    </ul>
  {/if}
{/snippet}

{#if feuille}
  {#key feuille}
    <FeuilleNotes evaluation={feuille} retour="L'examen" fermer={() => { feuille = null; relire(); }} {lire} {sessionFinie} />
  {/key}
{:else if v && o}
  <header class="bandeau">
    <div>
      <h1>{o.carte.titre}</h1>
      <p class="puces">
        <span class={["pastille", o.carte.ton]}>{o.carte.etat}</span>
        <span class="puce"><Users size={15} />{o.carte.pour}</span>
        <span class="puce"><CalendarRange size={15} />{o.carte.periode}</span>
        <span class="puce"><CalendarDays size={15} />{o.carte.quand}</span>
        <span class="puce libre">{o.carte.moyennes}</span>
      </p>
    </div>
    <button class="retour" onclick={sortir}><ArrowLeft size={17} /><span>Les examens</span></button>
  </header>

  {#if v.fait}<Fait texte={v.fait} de={v} />{/if}
  {#if refus && !panneau}<Refus message={refus} />{/if}
  {#if v.ferme}<p class="info"><Lock size={18} /><span>{v.ferme}</span></p>{/if}
  {#if panneau === "examen"}{@render formExamen()}{/if}
  {#if panneau === "epreuve"}{@render formEpreuve()}{/if}

  {#if o.onglets.length}
    <Onglets onglets={o.onglets} icones={{ resultats: ChartColumn, notes: NotebookPen, epreuves: ClipboardList }} titre="Que voir ?" disabled={envoi} aller={changerOnglet} />
  {/if}

  <div class={["examens-corps", charge && "charge"]}>
    {#if o.carte.statut === "preparation"}
      {#if o.fiche}
        <div class="examens-gestes">
          {#if o.matieres.some((m) => !m.posee)}<button class="secondaire" disabled={envoi} onclick={() => ouvrirEpreuve(null)}><Plus size={17} /> Ajouter une épreuve</button>{/if}
          {#if o.completer}<button class={o.jours.length ? "secondaire" : "principal"} disabled={envoi} onclick={() => agir("/bureau/examens_blancs/completer", { session: o.carte.session })}><ClipboardList size={17} /> {o.completer}</button>{/if}
          <span></span>
          <button class="lien" disabled={envoi} onclick={modifier}><Pencil size={15} /> Modifier l'examen</button>
          {#if o.retirer}<button class="lien danger" disabled={envoi} onclick={() => { fermer(); montrer("retirer"); }}><Trash2 size={15} /> Retirer l'examen</button>{/if}
        </div>
        {#if panneau === "retirer" && o.retirer}{@render confirmer(o.retirer, () => agir("/bureau/examens_blancs/retirer", { session: o.carte.session, version: o.carte.version }), true)}{/if}
      {/if}
      {@render lesEpreuves()}
      {#if o.fiche}
        {#if panneau === "lancer" && o.lancer}
          {@render confirmer(o.lancer, () => avancer("lancer"))}
        {:else}
          <section class="annee-bloc examens-suite">
            {#if o.lancer}
              <h3><CircleCheck size={18} /> Tout est prêt</h3>
              <p class="doux">Une fois lancé, chaque enseignant trouve ses feuilles de notes.</p>
              <button class="principal annee-ouvrir" disabled={envoi} onclick={() => { fermer(); montrer("lancer"); }}><Rocket size={18} /> {o.lancer.bouton}</button>
            {:else}
              <h3><Hourglass size={18} /> Avant de lancer</h3>
              <ul class="annee-obstacles">{#each o.empechements as x (x.phrase)}{@render obstacle(x)}{/each}</ul>
            {/if}
          </section>
        {/if}
      {/if}
    {:else if o.onglet === "epreuves"}
      {@render lesEpreuves()}
    {:else if o.onglet === "notes"}
      {#if o.sans_feuille}<p class="info"><Info size={18} /><span>{o.sans_feuille}</span></p>{/if}
      {#if panneau === "publier" && o.publier}
        {@render confirmer(o.publier, () => avancer("publier"))}
      {:else if panneau === "revenir" && o.revenir}
        {@render confirmer(o.revenir, () => avancer("revenir"))}
      {:else if o.publier || o.revenir}
        <div class="examens-gestes">
          {#if o.publier}<button class={o.publier.attention ? "secondaire" : "principal"} disabled={envoi} onclick={() => { fermer(); montrer("publier"); }}><Send size={17} /> Publier les résultats</button>{/if}
          <span></span>
          {#if o.revenir}<button class="lien" disabled={envoi} onclick={() => { fermer(); montrer("revenir"); }}><Undo2 size={16} /> {o.revenir.bouton}</button>{/if}
        </div>
      {/if}
      {#each o.suivi as e (e.epreuve)}
        <section class={["annee-bloc examens-suivi", couleurMatiere(e.matiere)]} data-epreuve={e.matiere}>
          <div class="examens-suivi-tete">
            <div><h3>{e.matiere}</h3><p class="doux">{e.quand} · {e.par}</p></div>
            <JaugeDe jauge={e.jauge} />
          </div>
          <div class="examens-feuilles">
            {#each e.feuilles as f (f.evaluation)}
              {#if f.ouvrable}
                <button class={["secondaire examens-feuille", f.a_noter && !f.complete && "a-noter"]} onclick={() => (feuille = f.evaluation)} aria-label={`${e.matiere}, ${f.classe} : ${f.compte}`}>
                  {#if f.complete}<CircleCheck size={16} class="fini" />{:else}<NotebookPen size={16} />{/if}
                  <strong>{f.classe}</strong><span>{f.compte}</span>
                </button>
              {:else}
                <span class="examens-feuille lu"><strong>{f.classe}</strong><span>{f.compte}</span></span>
              {/if}
            {/each}
          </div>
        </section>
      {/each}
    {:else if o.resultats}
      {const r = $derived(o.resultats)}
      {#if panneau === "rouvrir" && o.rouvrir}
        {@render confirmer(o.rouvrir, () => avancer("rouvrir"))}
      {:else}
        <div class="examens-gestes">
          {#if r.peut_imprimer}<button class="secondaire" disabled={envoi} onclick={imprimer}><Printer size={17} /> Imprimer la liste</button>{/if}
          <span></span>
          {#if o.rouvrir}<button class="lien" disabled={envoi} onclick={() => { fermer(); montrer("rouvrir"); }}><Undo2 size={16} /> {o.rouvrir.bouton}</button>{/if}
        </div>
      {/if}
      {#if o.corriger}<ul class="annee-obstacles examens-corriger">{@render obstacle(o.corriger)}</ul>{/if}

      <section class="annee-bloc examens-bilan">
        <div class="examens-moyenne"><span class="doux">Moyenne générale</span><strong>{r.moyenne}</strong><span class="doux">{r.bareme}</span></div>
        <div class="examens-reussite">
          <JaugeDe jauge={r.reussite} />
          {#if r.sans_moyenne}<p class="annee-alerte"><Info size={16} /> {r.sans_moyenne}</p>{/if}
          <p class="doux">{r.publies}</p>
        </div>
        {#if r.par_classe.length}
          <ul class="examens-classes">
            {#each r.par_classe as c (c.classe)}<li><strong>{c.classe}</strong><span class="examens-classe-moyenne">{c.moyenne}</span><JaugeDe jauge={c.jauge} /></li>{/each}
          </ul>
        {/if}
      </section>

      <section class="feuille liste-suivi">
        <div class="outils">
          <label class="saisie outil-recherche">
            <Search size={18} />
            <input id="chercher-resultat" bind:value={texte} oninput={chercher} placeholder="Chercher un élève" autocomplete="off" aria-label="Chercher un élève" />
          </label>
          {#if r.classes.length}<ChoixClasse id="classe-resultats" classes={r.classes} bind:valeur={classe} toutes="Toutes les classes" change={() => { page = 1; relire(); }} />{/if}
          {#if r.filtre}<button class="lien effacer" onclick={effacer}><FilterX size={16} /> Effacer les filtres</button>{/if}
        </div>
        {#if r.vide}
          <div class="vide-liste">
            {#if r.filtre}<SearchX size={34} />{:else}<Users size={34} />{/if}
            <p>{r.vide}</p>
          </div>
        {:else}
          <ul class="examens-resultats" aria-label="Résultats">
            {#each r.lignes as l (l.inscription)}
              <li data-eleve={l.nom_affiche}>
                <span class="moyennes-rang">{l.rang ?? "—"}</span>
                <span class="moyennes-nom"><strong>{l.nom_affiche}</strong><span class="doux">{l.classe}</span></span>
                {#if l.mention}<span class={["pastille", l.ton]}>{l.mention}</span>{/if}
                <span class="moyennes-valeur">{l.moyenne ?? "—"}</span>
              </li>
            {/each}
          </ul>
          <footer class="pied-liste">
            <span class="doux">{r.compte}</span>
            {#if r.pages > 1}
              <span class="pages">
                <button class="secondaire" disabled={r.page <= 1} onclick={() => allerPage(r.page - 1)} aria-label="Page précédente"><ChevronLeft size={17} /></button>
                <span>Page {r.page} sur {r.pages}</span>
                <button class="secondaire" disabled={r.page >= r.pages} onclick={() => allerPage(r.page + 1)} aria-label="Page suivante"><ChevronRight size={17} /></button>
              </span>
            {/if}
          </footer>
        {/if}
      </section>
    {/if}
  </div>
{:else if v}
  <header class="bandeau">
    <div>
      <h1>{v.titre}</h1>
      <p><GraduationCap size={17} /><span>{v.resume}</span></p>
    </div>
    <div class="bandeau-actions">
      {#if v.annees.length}
        <label class="classes-annee">
          <CalendarRange size={17} />
          <select aria-label="Année" value={v.annee} disabled={envoi} onchange={(ev) => changerAnnee(ev.currentTarget.value)}>
            {#each v.annees as a (a.annee)}<option value={a.annee}>{a.libelle}</option>{/each}
          </select>
        </label>
      {/if}
      {#if v.peut_gerer && !v.creation_impossible}<button class="principal bandeau-bouton" disabled={envoi} onclick={creer}><Plus size={18} /> Créer un examen blanc</button>{/if}
    </div>
  </header>

  {#if v.fait}<Fait texte={v.fait} de={v} />{/if}
  {#if v.ferme}<p class="info"><Lock size={18} /><span>{v.ferme}</span></p>{/if}
  {#if panneau === "examen"}{@render formExamen()}{/if}
  {#if v.creation_impossible}<ul class="annee-obstacles examens-corriger">{@render obstacle(v.creation_impossible)}</ul>{/if}

  <div class={["examens-corps", charge && "charge"]}>
    {#if v.bloque || v.vide}
      <div class="vide"><GraduationCap size={40} /><p>{v.bloque ?? v.vide}</p></div>
    {/if}
    {#each v.groupes as g (g.titre)}
      <h2 class="groupe">{g.titre}</h2>
      <ul class="evaluations">
        {#each g.sessions as s (s.session)}
          <li>
            <button class="evaluation" onclick={() => entrer(s)} data-examen={s.titre}>
              <span class="icone-carte"><GraduationCap size={20} /></span>
              <span class="ev-texte">
                <span class="ev-titre">{s.titre}</span>
                <span class="doux">{s.pour} · {s.quand}</span>
                <span class="doux">{s.periode} · {s.moyennes}</span>
              </span>
              {#if s.jauge}<JaugeDe jauge={s.jauge} />{:else if s.suite}<span class="doux">{s.suite}</span>{/if}
              <span class={["pastille", s.ton]}>{s.etat}</span>
              <ChevronRight size={18} />
            </button>
          </li>
        {/each}
      </ul>
    {/each}
  </div>
{:else}
  <div class="cartes">
    {#each [1, 2, 3] as i (i)}<div class="carte squelette"></div>{/each}
  </div>
{/if}

{#if aImprimer}
  <div class="impression" aria-hidden="true">
    <article class="papier examens-liste">
      <header class="papier-tete">
        <div><strong class="papier-ecole">{aImprimer.ecole}</strong><span>{aImprimer.annee}</span></div>
        <h2>{aImprimer.titre}</h2>
      </header>
      <p class="papier-date">{aImprimer.sous_titre}</p>
      <table class="papier-notes">
        <thead><tr><th>Rang</th><th>Élève</th><th>Classe</th><th class="n">Moyenne {aImprimer.bareme}</th><th>Mention</th></tr></thead>
        <tbody>
          {#each aImprimer.lignes as l (l.inscription)}
            <tr><td>{l.rang}</td><td><strong>{l.nom_affiche}</strong></td><td>{l.classe}</td><td class="n">{l.moyenne}</td><td>{l.mention ?? ""}</td></tr>
          {/each}
        </tbody>
      </table>
      <p class="papier-date">{aImprimer.bilan}</p>
    </article>
  </div>
{/if}
