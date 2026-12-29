<script lang="ts">
  // « Construire l'emploi du temps » (B21, D-079, D-080) : les horaires, communs ou propres à
  // des niveaux et des classes ; qui enseigne (un maître, des spécialistes) ; puis une semaine
  // type. On choisit une matière et on touche une case libre ; toucher une séance la déplace,
  // la fixe ou la retire. Enfin on la montre aux enseignants, on répond à leurs avis et on la
  // publie (D-081). Le moteur calcule les heures, les durées possibles et les conflits, et dit
  // ce qui empêche de publier.
  import { onMount, tick } from "svelte";
  import { moteur, phrase, sessionFinie as finie } from "../lib/moteur";
  import type { CaseSemaine, CibleGrille, EcranConstruire, EtapeConstruire, LigneHoraire, PauseJournee, SeancePlacee } from "../lib/types";
  import Refus from "../composants/Refus.svelte";
  import Fait from "../composants/Fait.svelte";
  import Fenetre from "../composants/Fenetre.svelte";
  import { couleurMatiere } from "../lib/matieres";
  import CalendarCog from "@lucide/svelte/icons/calendar-cog";
  import CalendarDays from "@lucide/svelte/icons/calendar-days";
  import CalendarPlus from "@lucide/svelte/icons/calendar-plus";
  import Clock from "@lucide/svelte/icons/clock";
  import Coffee from "@lucide/svelte/icons/coffee";
  import BookOpen from "@lucide/svelte/icons/book-open";
  import CircleCheck from "@lucide/svelte/icons/circle-check";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import Info from "@lucide/svelte/icons/info";
  import Plus from "@lucide/svelte/icons/plus";
  import X from "@lucide/svelte/icons/x";
  import Check from "@lucide/svelte/icons/check";
  import Trash from "@lucide/svelte/icons/trash-2";
  import History from "@lucide/svelte/icons/history";
  import School from "@lucide/svelte/icons/school";
  import Wand from "@lucide/svelte/icons/wand-sparkles";
  import Pin from "@lucide/svelte/icons/pin";
  import PinOff from "@lucide/svelte/icons/pin-off";
  import Move from "@lucide/svelte/icons/move";
  import MapPin from "@lucide/svelte/icons/map-pin";
  import DoorOpen from "@lucide/svelte/icons/door-open";
  import PenLine from "@lucide/svelte/icons/pen-line";
  import Hash from "@lucide/svelte/icons/hash";
  import Timer from "@lucide/svelte/icons/timer";
  import Send from "@lucide/svelte/icons/send";
  import Undo from "@lucide/svelte/icons/undo-2";
  import Eye from "@lucide/svelte/icons/eye";
  import MessageSquare from "@lucide/svelte/icons/message-square";
  import ListChecks from "@lucide/svelte/icons/list-checks";
  import Users from "@lucide/svelte/icons/users";
  import UserCheck from "@lucide/svelte/icons/user-check";
  import Star from "@lucide/svelte/icons/star";
  import Layers from "@lucide/svelte/icons/layers";

  let {
    lire,
    sessionFinie,
    voulue,
  }: {
    lire: <T>(chemin: string, corps?: object) => Promise<T | null>;
    sessionFinie: () => void;
    /** L'étape où un autre écran envoie. */
    voulue?: string;
  } = $props();

  type Ouvert = "" | "journee" | "cibles" | "retirer" | "maitre" | "heure" | "version" | "generer" | "supprimer" | "fiche" | "publier";

  let v = $state<EcranConstruire | null>(null);
  // svelte-ignore state_referenced_locally
  let etape = $state<EtapeConstruire | null>((voulue as EtapeConstruire) ?? null);
  let grille = $state<string | null>(null);
  let version = $state<string | null>(null);
  let classe = $state<string | null>(null);
  let ouvert = $state<Ouvert>("");
  let refus = $state("");
  let envoi = $state(false);
  let lecture = 0;

  // Journée type et heure ajoutée.
  let titre = $state("");
  let commun = $state(true);
  let cibles = $state<CibleGrille[]>([]);
  let groupe = $state("");
  let jours = $state<number[]>([]);
  let debut = $state("08:00");
  let duree = $state(60);
  let nombre = $state(5);
  let pauses = $state<PauseJournee[]>([{ apres: 2, duree: 15 }]);
  let hDebut = $state("");
  let hFin = $state("");
  let hPause = $state(false);
  // Le maître à qui confier la classe.
  let maitre = $state("");
  // Nouvelle semaine type.
  let nom = $state("");
  let des = $state("");
  let depart = $state("");
  let motif = $state("");
  // Publication : l'avis auquel on répond.
  let avis = $state("");
  let reponse = $state("");
  // Placer.
  let matiere = $state("");
  let longueur = $state(1);
  let salle = $state("");
  let choisie = $state<SeancePlacee | null>(null);
  let deplace = $state(false);

  const vue = () => ({ etape, grille, version, classe });
  const s = $derived(v?.semaine);
  const h = $derived(v?.horaires);
  const t = $derived(v?.enseignants);
  const p = $derived(v?.publication);
  const horaire = $derived(h?.grilles.find((g) => g.grille === grille));
  const choisi = $derived(t?.enseignants.find((x) => x.enseignant === maitre));
  const pretVersion = $derived(nom.trim() !== "" && des !== "" && (depart === "" || motif.trim() !== ""));

  onMount(relire);

  async function relire() {
    const n = ++lecture;
    refus = "";
    const e = await lire<EcranConstruire>("/bureau/construire", { vue: vue() });
    if (e && n === lecture) poser(e);
  }
  function poser(e: EcranConstruire) {
    v = e;
    etape = e.etape;
    grille = e.horaires.grille;
    version = e.semaine.version;
    classe = e.semaine.classe ?? e.enseignants.classe;
    ouvert = "";
    avis = "";
    choisie = null;
    deplace = false;
    // La matière choisie reste, tant qu'il lui manque des heures ; sinon la suivante.
    const m = e.semaine.matieres;
    if (!m.some((x) => x.attribution === matiere && x.ton === "attention")) {
      matiere = (m.find((x) => x.ton === "attention") ?? m[0])?.attribution ?? "";
    }
  }
  async function agir(action: object) {
    envoi = true;
    refus = "";
    try {
      poser(await moteur.appeler<EcranConstruire>("/bureau/construire/agir", { vue: vue(), action }));
    } catch (err) {
      if (finie(err)) sessionFinie();
      else refus = phrase(err);
    } finally {
      envoi = false;
    }
  }

  async function ouvrir(quoi: Ouvert, champ?: string) {
    ouvert = ouvert === quoi ? "" : quoi;
    refus = "";
    if (!ouvert || !v) return;
    jours = v.jours.map((j) => j.jour);
    if (quoi === "journee") {
      // On part de la journée montrée : souvent, seule la récréation change.
      const m = v.horaires.modele;
      if (m) {
        jours = [...m.jours];
        debut = m.debut.slice(0, 5);
        duree = m.duree;
        nombre = m.nombre;
        pauses = m.pauses.map((p) => ({ ...p }));
      }
      commun = v.horaires.sans_commun;
      titre = "";
      cibles = [];
      groupe = "Niveaux";
    }
    if (quoi === "cibles") {
      cibles = [...(horaire?.cibles ?? [])];
      groupe = "Niveaux";
    }
    if (quoi === "maitre") maitre = v.enseignants.maitre ?? "";
    if (quoi === "heure") {
      hDebut = "";
      hFin = "";
      hPause = false;
    }
    if (quoi === "version") {
      nom = v.semaine.nom_propose;
      des = v.semaine.date_proposee;
      depart = v.semaine.depart?.version ?? "";
      motif = "";
    }
    if (quoi === "fiche" && p) {
      nom = p.libelle;
      des = p.date_debut;
    }
    await tick();
    if (champ) document.querySelector<HTMLElement>(champ)?.focus();
  }
  // Le moteur attend « hh:mm:ss.0 » (règle 78).
  const heure = (t: string) => `${t}:00.0`;
  const basculer = (j: number) => (jours = jours.includes(j) ? jours.filter((x) => x !== j) : [...jours, j]);

  const cle = (c: CibleGrille) => JSON.stringify(c);
  const visee = (c: CibleGrille) => cibles.some((x) => cle(x) === cle(c));
  const viser = (c: CibleGrille) => (cibles = visee(c) ? cibles.filter((x) => cle(x) !== cle(c)) : [...cibles, c]);
  const autresHoraires = (suit: string | null) => (suit && suit !== grille ? h!.grilles.find((g) => g.grille === suit)?.libelle : "");

  /** La première place libre après la dernière pause, sinon avant. */
  function ajouterPause() {
    const prises = pauses.map((x) => x.apres);
    const places = Array.from({ length: Math.max(0, nombre - 1) }, (_, k) => k + 1).filter((k) => !prises.includes(k));
    const apres = places.find((k) => k > Math.max(0, ...prises) + 1) ?? places.at(-1);
    if (apres) pauses = [...pauses, { apres, duree: pauses.length ? 60 : 15 }];
  }
  const creerHoraires = () =>
    agir({
      type: "creer_horaires",
      cibles: commun ? [] : cibles,
      libelle: commun ? "" : titre,
      journee: { jours, debut: heure(debut), duree, nombre, pauses },
    });
  const ajouterHeure = () =>
    agir({
      type: "ajouter_heure",
      grille,
      heure: { jours, heure_debut: heure(hDebut), heure_fin: heure(hFin), type_creneau: hPause ? "pause" : "cours" },
    });
  function basculerJour(l: LigneHoraire, i: number) {
    const c = l.jours[i];
    if (c) agir({ type: "retirer_heures", creneaux: [c] });
    else
      agir({
        type: "ajouter_heure",
        grille,
        heure: {
          jours: [v!.jours[i].jour],
          heure_debut: l.debut,
          heure_fin: l.fin,
          type_creneau: l.pause ? "pause" : "cours",
          libelle: l.libelle,
        },
      });
  }

  /** La case accepte-t-elle ce qu'on tient (une matière et sa durée, ou une séance à déplacer) ? */
  const accepte = (c: CaseSemaine) =>
    s!.modifiable && c.libre && !!c.creneau && (deplace || (!choisie && matiere !== "" && c.durees.length >= longueur));
  function toucher(c: CaseSemaine) {
    if (deplace && choisie) agir({ type: "deplacer", seance: choisie.seance, creneau: c.creneau });
    else
      agir({
        type: "placer",
        version,
        attribution: matiere,
        creneau: c.creneau,
        creneau_fin: c.durees[longueur - 1].creneau_fin,
        salle: salle || null,
      });
  }
  function choisir(x: SeancePlacee) {
    choisie = choisie?.seance === x.seance ? null : x;
    deplace = false;
  }
</script>

{#if v && s}
  <header class="bandeau">
    <div>
      <h1>{v.titre}</h1>
      <p><CalendarCog size={17} /><span>{v.resume}</span></p>
    </div>
  </header>

  {#if v.bloque}
    <div class="vide"><Info size={34} /><p>{v.bloque}</p></div>
  {:else}
    <ul class="construire-etapes" aria-label="Étapes">
      {#each v.etapes as e, i (e.etape)}
        <li>
          <button class={["construire-etape", e.active && "actif"]} aria-pressed={e.active} onclick={() => { etape = e.etape; relire(); }}>
            <span class={["construire-numero", e.faite && "faite"]}>{#if e.faite}<Check size={18} />{:else}{i + 1}{/if}</span>
            <span class="ev-texte"><span class="ev-titre">{e.titre}</span><span class="doux">{e.detail}</span></span>
          </button>
        </li>
      {/each}
    </ul>

    {#if v.fait}<Fait texte={v.fait} de={v} />{/if}
    {#if v.a_regler.length}
      <ul class="construire-regler" aria-label="À régler">
        {#each v.a_regler as r, i (i)}<li><TriangleAlert size={16} /> {r}</li>{/each}
      </ul>
    {/if}
    {#if refus && !["journee", "maitre", "version", "fiche"].includes(ouvert)}<Refus message={refus} />{/if}

    {#if v.etape === "horaires"}{@render horaires()}{:else if v.etape === "enseignants"}{@render enseignants()}{:else if v.etape === "semaine"}{@render semaine()}{:else}{@render publication()}{/if}
  {/if}
{/if}

{#snippet choixJours()}
  <div class="construire-jours" role="group" aria-label="Jours">
    {#each v!.jours as j (j.jour)}
      <button type="button" class={["construire-jour", jours.includes(j.jour) && "actif"]} aria-pressed={jours.includes(j.jour)} aria-label={j.nom} onclick={() => basculer(j.jour)}>{j.court}</button>
    {/each}
  </div>
{/snippet}

{#snippet choixCibles()}
  <div class="construire-cibles">
    <div class="ecrire-publics segments" role="group" aria-label="Choisir par">
      {#each h!.cibles as g (g.titre)}
        <button type="button" class={["ecrire-public", groupe === g.titre && "actif"]} aria-pressed={groupe === g.titre} onclick={() => (groupe = g.titre)}>{g.titre}</button>
      {/each}
    </div>
    <div class="construire-jours" role="group" aria-label="Qui suit ces horaires">
      {#each h!.cibles.find((g) => g.titre === groupe)?.choix ?? [] as c (cle(c.cible))}
        <button type="button" class={["construire-jour", visee(c.cible) && "actif"]} aria-pressed={visee(c.cible)} onclick={() => viser(c.cible)}>
          {c.libelle}{#if autresHoraires(c.suit)}<small class="construire-deja">{autresHoraires(c.suit)}</small>{/if}
        </button>
      {/each}
    </div>
  </div>
{/snippet}

{#snippet horaires()}
  <div class="construire-barre">
    {#if h!.grilles.length > 1}
      <div class="ecrire-publics" role="group" aria-label="Horaires de">
        {#each h!.grilles as g (g.grille)}
          <button class={["ecrire-public", grille === g.grille && "actif"]} aria-pressed={grille === g.grille} onclick={() => { grille = g.grille; relire(); }}>{g.libelle}</button>
        {/each}
      </div>
    {/if}
    <span class="construire-actions">
      {#if h!.peut_reprendre}
        <button class="secondaire" disabled={envoi} onclick={() => agir({ type: "reprendre_horaires" })}><History size={17} /> Reprendre l'an dernier</button>
      {/if}
      {#if h!.grille}
        <button class="secondaire" onclick={() => ouvrir("heure", "#heure-debut")}><Plus size={17} /> Ajouter une heure</button>
      {/if}
      <button class={h!.grille ? "secondaire" : "principal"} onclick={() => ouvrir("journee", "#journee-debut")}>
        <CalendarPlus size={17} /> {h!.grille ? "Autres horaires" : "Décrire une journée"}
      </button>
    </span>
  </div>
  {#if h!.manque}<p class="info-suivi"><TriangleAlert size={18} /> {h!.manque}</p>{/if}

  {#if ouvert === "journee"}
    <Fenetre fermer={() => (ouvert = "")}>
      <form class="formulaire incident-form" onsubmit={(e) => { e.preventDefault(); creerHoraires(); }}>
        <header class="entete">
          <span class="pastille-icone"><Clock size={24} /></span>
          <div>
            <h1>{commun ? "Une journée de cours" : "D'autres horaires"}</h1>
            <p>{commun ? "Tous les jours choisis reçoivent les mêmes heures ; on ajuste ensuite." : "Pour des classes qui n'ont pas les mêmes heures, ou pas la même récréation."}</p>
          </div>
        </header>
        <div class="corps incident-corps">
          {#if h!.sans_commun}
            <div class="ecrire-publics segments" role="group" aria-label="Pour">
              <button type="button" class={["ecrire-public", commun && "actif"]} aria-pressed={commun} onclick={() => (commun = true)}><School size={15} /> Toute l'école</button>
              <button type="button" class={["ecrire-public", !commun && "actif"]} aria-pressed={!commun} onclick={() => (commun = false)}><Users size={15} /> Certaines classes</button>
            </div>
          {/if}
          {#if !commun}
            <span class="etiquette"><Users size={16} /> Pour qui ?</span>
            {@render choixCibles()}
          {/if}
          <div class="construire-champs">
            {#if !commun}
              <span>
                <label class="etiquette" for="journee-titre">Nom <span class="doux">facultatif</span></label>
                <span class="saisie"><BookOpen size={18} /><input id="journee-titre" bind:value={titre} autocomplete="off" placeholder="Petites classes" /></span>
              </span>
            {/if}
            <span>
              <label class="etiquette" for="journee-debut">Premier cours à</label>
              <span class="saisie"><Clock size={18} /><input id="journee-debut" type="time" bind:value={debut} required /></span>
            </span>
            <span>
              <label class="etiquette" for="journee-duree">Durée d'un cours <span class="doux">minutes</span></label>
              <span class="saisie"><Timer size={18} /><input id="journee-duree" type="number" min="5" max="240" bind:value={duree} required /></span>
            </span>
            <span>
              <label class="etiquette" for="journee-nombre">Cours par jour</label>
              <span class="saisie"><Hash size={18} /><input id="journee-nombre" type="number" min="1" max="20" bind:value={nombre} required /></span>
            </span>
          </div>
          <span class="etiquette"><Coffee size={16} /> Pauses</span>
          <div class="construire-pauses">
            {#each pauses as x, i (i)}
              <span class="construire-pause-type">
                <select aria-label={`Pause ${i + 1}`} bind:value={x.apres}>
                  {#each { length: Math.max(0, (nombre || 1) - 1) } as _, k (k)}<option value={k + 1}>Après {k + 1} cours</option>{/each}
                </select>
                <input aria-label={`Durée de la pause ${i + 1}, en minutes`} type="number" min="5" max="240" bind:value={x.duree} required />
                <span class="doux">min</span>
                <button type="button" class="lien" aria-label={`Enlever la pause ${i + 1}`} onclick={() => (pauses = pauses.filter((_, k) => k !== i))}><X size={17} /></button>
              </span>
            {/each}
            {#if pauses.length < 4 && nombre > pauses.length + 1}
              <button type="button" class="lien construire-ajouter" onclick={ajouterPause}><Plus size={16} /> Ajouter une pause</button>
            {/if}
          </div>
          <span class="etiquette"><CalendarDays size={16} /> Jours</span>
          {@render choixJours()}
          {#if refus}<Refus message={refus} />{/if}
          <div class="panneau-actions">
            <button type="button" class="secondaire" disabled={envoi} onclick={() => (ouvert = "")}><X size={16} /> Annuler</button>
            <button class="principal" disabled={envoi || !jours.length || !debut || (!commun && !cibles.length)}>{envoi ? "…" : "Créer les horaires"}</button>
          </div>
        </div>
      </form>
    </Fenetre>
  {:else if ouvert === "heure"}
    <form class="panneau-suivi construire-panneau" onsubmit={(e) => { e.preventDefault(); ajouterHeure(); }}>
      <div class="construire-ligne">
        <span><label for="heure-debut">De</label><input id="heure-debut" type="time" bind:value={hDebut} required /></span>
        <span><label for="heure-fin">À</label><input id="heure-fin" type="time" bind:value={hFin} required /></span>
        <span><label for="heure-type">C'est</label>
          <select id="heure-type" bind:value={hPause}><option value={false}>Un cours</option><option value={true}>Une pause</option></select>
        </span>
        <span class="construire-large"><span class="construire-etiquette">Jours</span>{@render choixJours()}</span>
      </div>
      <div class="suivi-actions construire-fin">
        <button class="principal" disabled={envoi || !jours.length || !hDebut || !hFin}>{envoi ? "…" : "Ajouter"}</button>
      </div>
    </form>
  {/if}

  {#if horaire && h!.grilles.length > 1}
    <div class="construire-suivi">
      <Users size={16} /> <span>Suivis par <strong>{horaire.pour}</strong></span>
      {#if !horaire.toute_l_ecole}
        <button class="lien" onclick={() => ouvrir("cibles")}><PenLine size={15} /> Changer</button>
        <button class="lien construire-supprimer" onclick={() => ouvrir("retirer")}><Trash size={15} /> Retirer</button>
      {/if}
    </div>
  {/if}
  {#if ouvert === "cibles"}
    <div class="panneau-suivi construire-panneau">
      {@render choixCibles()}
      <div class="suivi-actions construire-fin">
        <button class="secondaire" onclick={() => (ouvert = "")}>Annuler</button>
        <button class="principal" disabled={envoi} onclick={() => agir({ type: "changer_cibles", grille, cibles })}>{envoi ? "…" : "Enregistrer"}</button>
      </div>
    </div>
  {:else if ouvert === "retirer"}
    <div class="panneau-suivi construire-panneau">
      <p class="construire-confirmer"><Trash size={18} /> Retirer ces horaires ? Leurs classes suivront ceux de leur niveau, de leur cycle ou de l'école.</p>
      <div class="suivi-actions construire-fin">
        <button class="secondaire" onclick={() => (ouvert = "")}>Garder</button>
        <button class="principal danger" disabled={envoi} onclick={() => agir({ type: "retirer_horaires", grille })}>Retirer les horaires</button>
      </div>
    </div>
  {/if}

  <section class="feuille">
    {#if h!.vide}
      <div class="vide-liste"><Clock size={34} /><p>{h!.vide}</p></div>
    {:else}
      <ul class="construire-heures" aria-label="Heures de la journée">
        {#each h!.lignes as l (l.heures + l.libelle)}
          <li class={["construire-heure", l.pause && "pause"]}>
            <span class="changement-heure">{#if l.pause}<Coffee size={15} />{:else}<Clock size={15} />{/if} {l.heures}</span>
            <span class="construire-quoi">{l.libelle}</span>
            <span class="construire-jours">
              {#each l.jours as c, i (i)}
                <button class={["construire-jour", c && "actif"]} disabled={envoi} aria-pressed={!!c} aria-label={`${v!.jours[i].nom} ${l.heures}`} onclick={() => basculerJour(l, i)}>{v!.jours[i].court}</button>
              {/each}
            </span>
            <button class="lien construire-retirer" disabled={envoi} aria-label={`Retirer ${l.heures}`} onclick={() => agir({ type: "retirer_heures", creneaux: l.jours.filter((c) => c) })}><Trash size={17} /></button>
          </li>
        {/each}
      </ul>
      <p class="doux construire-aide"><Info size={15} /> Toucher un jour l'ajoute ou le retire pour cette heure.</p>
    {/if}
  </section>
{/snippet}

{#snippet enseignants()}
  {#if t!.classes.length}
    <div class="construire-barre">
      <label class="saisie construire-version">
        <School size={18} />
        <select id="classe-enseignants" bind:value={classe} onchange={relire} aria-label="Classe">
          {#each t!.classes as c (c.classe)}<option value={c.classe}>{c.libelle}</option>{/each}
        </select>
      </label>
      {#if t!.modifiable && t!.matieres.length}
        <span class="construire-actions">
          {#if t!.maitre}
            <button class="lien construire-supprimer" disabled={envoi} onclick={() => agir({ type: "par_matiere", classe, numero: t!.numero })}><Users size={16} /> Un enseignant par matière</button>
          {/if}
          <button class="secondaire" onclick={() => ouvrir("maitre", "#maitre")}><UserCheck size={17} /> {t!.maitre ? "Changer de maître" : "Confier à un maître"}</button>
        </span>
      {/if}
    </div>
  {/if}

  {#if ouvert === "maitre"}
    <Fenetre fermer={() => (ouvert = "")}>
      <form class="formulaire incident-form" onsubmit={(e) => {
        e.preventDefault();
        if (maitre) agir({ type: "confier", classe, numero: t!.numero, maitre, malgre_autre_classe: !!choisi?.prevenir });
      }}>
        <header class="entete">
          <span class="pastille-icone"><UserCheck size={24} /></span>
          <div>
            <h1>Le maître de la classe</h1>
            <p>{t!.avant_confier}</p>
          </div>
        </header>
        <div class="corps incident-corps">
          <label class="etiquette" for="maitre">Maître ou maîtresse</label>
          <span class="saisie"><UserCheck size={18} />
            <select id="maitre" bind:value={maitre}>
              <option value="" disabled>Choisir</option>
              {#each t!.enseignants as x (x.enseignant)}<option value={x.enseignant}>{x.libelle}</option>{/each}
            </select>
          </span>
          {#if choisi?.prevenir}<p class="info-suivi construire-prevenir"><TriangleAlert size={18} /> {choisi.prevenir}</p>{/if}
          {#if refus}<Refus message={refus} />{/if}
          <div class="panneau-actions">
            <button type="button" class="secondaire" disabled={envoi} onclick={() => (ouvert = "")}><X size={16} /> Annuler</button>
            <button class="principal" disabled={!maitre || envoi}>{envoi ? "…" : choisi?.prevenir ? "Confier quand même" : "Confier la classe"}</button>
          </div>
        </div>
      </form>
    </Fenetre>
  {/if}

  <section class="feuille">
    {#if t!.vide}
      <div class="vide-liste"><Users size={34} /><p>{t!.vide}</p></div>
    {:else}
      <p class="construire-organisation">{#if t!.maitre}<UserCheck size={18} />{:else}<Users size={18} />{/if} {t!.organisation}</p>
      <ul class="construire-heures" aria-label="Matières de la classe">
        {#each t!.matieres as m (m.matiere)}
          <li class="construire-cours">
            <BookOpen size={18} />
            <span class="ev-texte"><span class="ev-titre">{m.libelle}</span><span class="doux">{m.heures}</span></span>
            {#if m.role}<span class={["pastille", m.ton]}>{m.role}</span>{:else}<span></span>{/if}
            <select aria-label={`Enseignant de ${m.libelle}`} disabled={!t!.modifiable || envoi} value={m.enseignant ?? ""} onchange={(e) => agir({ type: "attribuer", classe, matiere: m.matiere, enseignant: e.currentTarget.value })}>
              <option value="" disabled>Choisir</option>
              {#each t!.enseignants as x (x.enseignant)}<option value={x.enseignant}>{x.libelle}</option>{/each}
            </select>
          </li>
        {/each}
      </ul>
    {/if}
  </section>
{/snippet}

{#snippet choixVersion()}
  {#if s!.versions.length}
    <label class="saisie construire-version">
      <Layers size={18} />
      <select id="version-edt" bind:value={version} onchange={relire} aria-label="Semaine type">
        {#each s!.versions as x (x.version)}<option value={x.version}>{x.libelle}</option>{/each}
      </select>
    </label>
  {/if}
{/snippet}

{#snippet semaine()}
  <div class="construire-barre">
    {@render choixVersion()}
    <span class="construire-actions">
      {#if s!.modifiable}
        <button class="lien construire-supprimer" onclick={() => ouvrir("supprimer")}><Trash size={16} /> Supprimer</button>
        <button class="secondaire" onclick={() => ouvrir("generer")}><Wand size={17} /> Générer</button>
      {/if}
      <button class={s!.modifiable ? "secondaire" : "principal"} onclick={() => ouvrir("version", "#version-nom")}><CalendarPlus size={17} /> Nouvelle</button>
    </span>
  </div>

  {#if ouvert === "version"}
    <Fenetre fermer={() => (ouvert = "")}>
      <form class="formulaire incident-form" onsubmit={(e) => {
        e.preventDefault();
        if (pretVersion) agir({ type: "creer_version", libelle: nom, date_debut: des, depart: depart || null, motif: motif.trim() || null });
      }}>
        <header class="entete">
          <span class="pastille-icone"><CalendarPlus size={24} /></span>
          <div>
            <h1>Nouvelle semaine type</h1>
            <p>Un brouillon, que les enseignants ne voient pas.</p>
          </div>
        </header>
        <div class="corps incident-corps">
          <div class="construire-champs">
            <span>
              <label class="etiquette" for="version-nom">Nom</label>
              <span class="saisie"><BookOpen size={18} /><input id="version-nom" bind:value={nom} autocomplete="off" /></span>
            </span>
            <span>
              <label class="etiquette" for="version-des">Valable dès le</label>
              <span class="saisie"><CalendarDays size={18} /><input id="version-des" type="date" bind:value={des} /></span>
            </span>
          </div>
          {#if s!.depart}
            <label class="etiquette" for="version-depart">Partir de</label>
            <span class="saisie"><Layers size={18} />
              <select id="version-depart" bind:value={depart}>
                <option value={s!.depart.version}>{s!.depart.libelle}</option>
                <option value="">Une semaine vide</option>
              </select>
            </span>
            {#if depart}
              <label class="etiquette" for="version-motif">Pourquoi ce changement ?</label>
              <span class="saisie"><PenLine size={18} /><input id="version-motif" bind:value={motif} autocomplete="off" placeholder="Par exemple : départ d'un enseignant" /></span>
            {/if}
          {/if}
          {#if refus}<Refus message={refus} />{/if}
          <div class="panneau-actions">
            <button type="button" class="secondaire" disabled={envoi} onclick={() => (ouvert = "")}><X size={16} /> Annuler</button>
            <button class="principal" disabled={!pretVersion || envoi}>{envoi ? "…" : "Créer le brouillon"}</button>
          </div>
        </div>
      </form>
    </Fenetre>
  {:else if ouvert === "generer"}
    <div class="panneau-suivi construire-panneau">
      <p class="construire-confirmer"><Wand size={18} /> {s!.avant_generer}</p>
      <div class="suivi-actions construire-fin">
        <button class="secondaire" onclick={() => (ouvert = "")}>Annuler</button>
        <button class="principal" disabled={envoi} onclick={() => agir({ type: "generer", version, numero: s!.numero })}>{envoi ? "Un instant…" : "Générer la semaine"}</button>
      </div>
    </div>
  {:else if ouvert === "supprimer"}
    <div class="panneau-suivi construire-panneau">
      <p class="construire-confirmer"><Trash size={18} /> Supprimer cette semaine type, ses séances et ses avis ?</p>
      <div class="suivi-actions construire-fin">
        <button class="secondaire" onclick={() => (ouvert = "")}>Garder</button>
        <button class="principal danger" disabled={envoi} onclick={() => agir({ type: "supprimer_version", version, numero: s!.numero })}>Supprimer la semaine type</button>
      </div>
    </div>
  {/if}

  {#if s!.version}
    {#if s!.classes.length}
      <div class="construire-barre">
        <label class="saisie construire-classe">
          <School size={18} />
          <select id="classe-edt" bind:value={classe} onchange={relire} aria-label="Classe">
            {#each s!.classes as c (c.classe)}<option value={c.classe}>{c.libelle}</option>{/each}
          </select>
        </label>
        {#if s!.horaire}<span class="pastille info"><Clock size={14} /> Horaires : {s!.horaire}</span>{/if}
        {#if s!.conflits.length}
          <details class="construire-conflits">
            <summary class="pastille alerte"><TriangleAlert size={14} /> {s!.etat_conflits}</summary>
            <ul>{#each s!.conflits as c, i (i)}<li>{c}</li>{/each}</ul>
          </details>
        {/if}
        {#if s!.modifiable && !s!.vide && !choisie}
          <span class="panneau-suivi construire-reglages">
            <label class="construire-salle"><Timer size={15} />
              <select aria-label="Durée" bind:value={longueur}>
                <option value={1}>1 cours</option>
                <option value={2}>2 cours à la suite</option>
                <option value={3}>3 cours à la suite</option>
              </select>
            </label>
            {#if s!.salles.length}
              <label class="construire-salle"><DoorOpen size={15} />
                <select aria-label="Salle" bind:value={salle}>
                  <option value="">Salle de la classe</option>
                  {#each s!.salles as x (x.salle)}<option value={x.salle}>{x.libelle}</option>{/each}
                </select>
              </label>
            {/if}
          </span>
        {/if}
      </div>
    {/if}
    {#if s!.figee}<p class="info-suivi"><Info size={18} /> {s!.figee}</p>{/if}

    {#if s!.modifiable && !s!.vide}
      {#if choisie}
        <div class="panneau-suivi construire-palette" data-seance={choisie.matiere}>
          <div class="construire-tenue">
            <span class="ev-texte"><span class="ev-titre">{choisie.matiere} · {choisie.enseignant}</span><span class="doux">{choisie.quand}</span></span>
            <button class="lien" aria-label="Fermer" onclick={() => (choisie = null)}><X size={19} /></button>
          </div>
          {#each choisie.conflits as c, i (i)}<p class="construire-conflit"><TriangleAlert size={15} /> {c}</p>{/each}
          <div class="ecrire-publics">
            <button class={["ecrire-public", deplace && "actif"]} aria-pressed={deplace} onclick={() => (deplace = !deplace)}><Move size={15} /> Déplacer</button>
            <button class="ecrire-public" disabled={envoi} onclick={() => agir({ type: "fixer", seance: choisie!.seance, fixee: !choisie!.fixee })}>
              {#if choisie.fixee}<PinOff size={15} /> Libérer{:else}<Pin size={15} /> Fixer{/if}
            </button>
            <button class="ecrire-public" disabled={envoi} onclick={() => agir({ type: "retirer_seance", seance: choisie!.seance })}><Trash size={15} /> Retirer</button>
            {#if s!.salles.length}
              <label class="construire-salle"><DoorOpen size={15} />
                <select aria-label="Salle" value={choisie.salle_choisie ?? ""} onchange={(e) => agir({ type: "changer_salle", seance: choisie!.seance, salle: e.currentTarget.value || null })}>
                  <option value="">Salle de la classe</option>
                  {#each s!.salles as x (x.salle)}<option value={x.salle}>{x.libelle}</option>{/each}
                </select>
              </label>
            {/if}
          </div>
          {#if deplace}<p class="construire-aide-palette"><Move size={15} /> Toucher la case où la mettre.</p>{/if}
        </div>
      {:else}
        <div class="panneau-suivi construire-palette">
          <div class="construire-matieres" role="group" aria-label="Matière à placer">
            {#each s!.matieres as m (m.attribution)}
              <button class={["construire-matiere", couleurMatiere(m.matiere), matiere === m.attribution && "actif"]} aria-pressed={matiere === m.attribution} onclick={() => (matiere = m.attribution)}>
                <span class="construire-reste"><strong>{m.matiere}</strong><span class={["pastille", m.ton]}>{m.reste}</span></span>
                <span class="doux">{#if m.specialiste}<Star class="construire-etoile" size={13} aria-label="Spécialiste" />{/if} {m.enseignant} · {m.avancement}</span>
              </button>
            {/each}
          </div>
          <p class="construire-aide-palette"><Plus size={15} /> Choisir une matière, puis toucher une case libre.</p>
        </div>
      {/if}
    {/if}

    {#if s!.rangees.length}
      <section class="feuille edt">
        <div class="edt-grille" style:--jours={v!.jours.length}>
          <div class="edt-coin"><Clock size={16} /></div>
          {#each v!.jours as j (j.jour)}<div class="edt-jour"><strong>{j.nom}</strong></div>{/each}
          {#each s!.rangees as r (r.heures)}
            <div class="edt-heures">{r.heures}</div>
            {#if r.pause}
              <div class="construire-pause"><Coffee size={15} /> {r.pause}</div>
            {:else}
              {#each r.cases as c, i (i)}
                <div class={["edt-case", !c.creneau && !c.seances.length && "ferme"]}>
                  {#each c.seances as x (x.seance)}
                    <button
                      class={["edt-seance construire-seance", couleurMatiere(x.matiere), x.conflits.length ? "alerte" : "", choisie?.seance === x.seance && "tenue"]}
                      disabled={!s!.modifiable}
                      onclick={() => choisir(x)}
                    >
                      <strong class="edt-matiere">{x.matiere}</strong>
                      {#if x.suite}
                        <span class="edt-detail">suite</span>
                      {:else}
                        <span class="edt-detail">{x.enseignant}</span>
                        {#if x.salle}<span class="edt-salle"><MapPin size={13} /> {x.salle}</span>{/if}
                      {/if}
                      {#if x.fixee}<span class="construire-fixee" title="Fixée"><Pin size={13} /></span>{/if}
                    </button>
                  {/each}
                  {#if accepte(c)}
                    <button class="construire-libre" disabled={envoi} aria-label={`Placer ${c.quand}`} onclick={() => toucher(c)}>{#if deplace}<Move size={17} />{:else}<Plus size={17} />{/if}</button>
                  {/if}
                </div>
              {/each}
            {/if}
          {/each}
        </div>
      </section>
    {/if}
    {#if s!.remarques.length}
      <ul class="construire-remarques" aria-label="Remarques">{#each s!.remarques as r, i (i)}<li><Info size={15} /> {r}</li>{/each}</ul>
    {/if}
  {/if}
  {#if s!.vide}
    <section class="feuille"><div class="vide-liste"><CalendarDays size={34} /><p>{s!.vide}</p></div></section>
  {/if}
{/snippet}

{#snippet publication()}
  {#if !p}
    <section class="feuille"><div class="vide-liste"><CalendarDays size={34} /><p>{s!.vide}</p></div></section>
  {:else}
    <div class="construire-barre">
      {@render choixVersion()}
      <span class={["pastille", p.ton]}>{p.statut}</span>
      <span class="construire-actions">
        {#if p.modifiable}
          <button class="secondaire" onclick={() => ouvrir("fiche", "#fiche-nom")}><PenLine size={17} /> Nom et date</button>
          <button class="principal" disabled={!!p.empeche} onclick={() => ouvrir("publier")}><Send size={17} /> Publier</button>
        {/if}
      </span>
    </div>

    {#if ouvert === "fiche"}
      <Fenetre fermer={() => (ouvert = "")}>
        <form class="formulaire incident-form" onsubmit={(e) => {
          e.preventDefault();
          if (nom.trim() && des) agir({ type: "modifier_version", version: p.version, numero: p.numero, libelle: nom, date_debut: des });
        }}>
          <header class="entete">
            <span class="pastille-icone"><PenLine size={24} /></span>
            <div><h1>Nom et date</h1><p>Le premier jour où cette semaine vaudra, une fois publiée.</p></div>
          </header>
          <div class="corps incident-corps">
            <div class="construire-champs">
              <span>
                <label class="etiquette" for="fiche-nom">Nom</label>
                <span class="saisie"><BookOpen size={18} /><input id="fiche-nom" bind:value={nom} autocomplete="off" /></span>
              </span>
              <span>
                <label class="etiquette" for="fiche-des">Valable dès le</label>
                <span class="saisie"><CalendarDays size={18} /><input id="fiche-des" type="date" bind:value={des} /></span>
              </span>
            </div>
            {#if refus}<Refus message={refus} />{/if}
            <div class="panneau-actions">
              <button type="button" class="secondaire" disabled={envoi} onclick={() => (ouvert = "")}><X size={16} /> Annuler</button>
              <button class="principal" disabled={!nom.trim() || !des || envoi}>{envoi ? "…" : "Enregistrer"}</button>
            </div>
          </div>
        </form>
      </Fenetre>
    {:else if ouvert === "publier"}
      <div class="panneau-suivi construire-panneau publier-confirmer">
        <p class="construire-confirmer"><Send size={18} /> <strong>Publier « {p.libelle} » ?</strong></p>
        <ul>{#each p.avant_publier as x, i (i)}<li>{x}</li>{/each}</ul>
        <div class="suivi-actions construire-fin">
          <button class="secondaire" onclick={() => (ouvert = "")}>Pas encore</button>
          <button class="principal" disabled={envoi} onclick={() => agir({ type: "publier", version: p.version, numero: p.numero })}>{envoi ? "…" : "Publier la semaine"}</button>
        </div>
      </div>
    {/if}

    <div class={["publier-colonnes", !p.modifiable && "seule"]}>
      <section class="feuille publier-bloc" aria-label="Les enseignants">
        <h2><Users size={19} /> Les enseignants</h2>
        <p class="doux">{p.consultation}</p>
        {#if p.modifiable && p.sans_compte}<p class="publier-note"><Info size={16} /> {p.sans_compte}</p>{/if}
        {#if p.en_consultation}
          <button class="secondaire" disabled={envoi} onclick={() => agir({ type: "consulter", version: p.version, numero: p.numero, montrer: false })}><Undo size={17} /> Reprendre en brouillon</button>
        {:else if p.modifiable}
          <button class="secondaire" disabled={envoi || !p.montrable} onclick={() => agir({ type: "consulter", version: p.version, numero: p.numero, montrer: true })}><Eye size={17} /> Montrer aux enseignants</button>
        {/if}

        <h3><MessageSquare size={17} /> Leurs avis</h3>
        {#if p.sans_avis}<p class="doux">{p.sans_avis}</p>{/if}
        <ul class="publier-avis">
          {#each p.avis as a (a.avis)}
            <li>
              <div class="publier-tete"><strong>{a.enseignant}</strong><span class="doux">{a.recu}</span><span class={["pastille", a.ton]}>{a.etat}</span></div>
              <p>{a.texte}</p>
              {#if a.reponse}<p class="publier-reponse">{a.reponse}</p>{/if}
              {#if a.a_traiter}
                {#if avis === a.avis}
                  <label for="reponse-avis">Réponse <span class="doux">facultative</span></label>
                  <input id="reponse-avis" bind:value={reponse} autocomplete="off" placeholder="Par exemple : cours déplacé au jeudi" />
                  <div class="suivi-actions">
                    <button class="principal" disabled={envoi} onclick={() => agir({ type: "traiter_avis", avis: a.avis, retenu: true, reponse })}>Pris en compte</button>
                    <button class="secondaire" disabled={envoi} onclick={() => agir({ type: "traiter_avis", avis: a.avis, retenu: false, reponse })}>Non retenu</button>
                    <button class="lien" onclick={() => (avis = "")}>Plus tard</button>
                  </div>
                {:else}
                  <button class="lien publier-repondre" onclick={() => { avis = a.avis; reponse = ""; }}><PenLine size={15} /> Répondre</button>
                {/if}
              {/if}
            </li>
          {/each}
        </ul>
      </section>

      {#if p.modifiable}
        <section class="feuille publier-bloc" aria-label="Avant de publier">
          <h2><ListChecks size={19} /> Avant de publier</h2>
          <p class="doux">{p.periode}</p>
          <ul class="publier-controles">
            {#each p.controles as c, i (i)}
              <li class={c.ton}>
                {#if c.ton === "bon"}<CircleCheck size={19} />{:else}<TriangleAlert size={19} />{/if}
                <div>
                  <strong>{c.titre}</strong>
                  {#each c.details as d, k (k)}<span class="doux">{d}</span>{/each}
                </div>
              </li>
            {/each}
          </ul>
        </section>
      {/if}
    </div>
  {/if}
{/snippet}
