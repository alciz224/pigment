<script lang="ts">
  // « Dispenses » (B25, D-084) : dispenser un élève d'une matière, prolonger ou écourter, passer
  // ses notes en « dispensé ». Le moteur compte, classe, propose les dates et rédige tout.
  import { onMount, tick } from "svelte";
  import { moteur, phrase, sessionFinie as finie } from "../lib/moteur";
  import type { EcranDispenses, EleveADispenser, GroupeDispense, LigneDispense } from "../lib/types";
  import Refus from "../composants/Refus.svelte";
  import Fait from "../composants/Fait.svelte";
  import Fenetre from "../composants/Fenetre.svelte";
  import ShieldCheck from "@lucide/svelte/icons/shield-check";
  import NotebookPen from "@lucide/svelte/icons/notebook-pen";
  import CalendarClock from "@lucide/svelte/icons/calendar-clock";
  import CalendarDays from "@lucide/svelte/icons/calendar-days";
  import History from "@lucide/svelte/icons/history";
  import BookOpen from "@lucide/svelte/icons/book-open";
  import UserRound from "@lucide/svelte/icons/user-round";
  import Paperclip from "@lucide/svelte/icons/paperclip";
  import TextQuote from "@lucide/svelte/icons/text-quote";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import Info from "@lucide/svelte/icons/info";
  import Plus from "@lucide/svelte/icons/plus";
  import Search from "@lucide/svelte/icons/search";
  import SearchX from "@lucide/svelte/icons/search-x";
  import FilterX from "@lucide/svelte/icons/filter-x";
  import Check from "@lucide/svelte/icons/check";
  import PenLine from "@lucide/svelte/icons/pen-line";
  import Trash from "@lucide/svelte/icons/trash-2";
  import X from "@lucide/svelte/icons/x";
  import ChevronLeft from "@lucide/svelte/icons/chevron-left";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";

  let {
    lire,
    sessionFinie,
  }: {
    lire: <T>(chemin: string, corps?: object) => Promise<T | null>;
    sessionFinie: () => void;
  } = $props();

  let v = $state<EcranDispenses | null>(null);
  let groupe = $state<GroupeDispense | null>(null);
  let texte = $state("");
  let classe = $state("");
  let page = $state(1);
  let charge = $state(false);
  let refus = $state("");
  let envoi = $state(false);
  let formulaire = $state(false);
  let panneau = $state<{ dispense: string; quoi: "modifier" | "retirer" } | null>(null);
  let eleve = $state<EleveADispenser | null>(null);
  let recherche = $state("");
  let trouves = $state<EleveADispenser[]>([]);
  let cherche = $state(false);
  let matiere = $state("");
  let debut = $state("");
  let fin = $state("");
  let motif = $state("");
  let justificatif = $state("");
  let lecture = 0;
  let minuterie: ReturnType<typeof setTimeout> | undefined;
  let minuterieEleve: ReturnType<typeof setTimeout> | undefined;

  const vue = () => ({ groupe, texte: texte.trim() || null, classe: classe || null, page });
  const complet = $derived(debut !== "" && fin !== "" && motif.trim() !== "" && justificatif !== "");
  const pret = $derived(!!eleve && !eleve.empeche && matiere !== "" && complet);

  onMount(relire);

  function poser(e: EcranDispenses) {
    v = e;
    page = e.page;
    groupe = e.cartes.find((c) => c.actif)?.groupe ?? null;
  }
  // Une réponse tardive ne ferme pas un panneau ouvert entre-temps (E-124).
  async function relire() {
    const n = ++lecture;
    charge = true;
    const e = await lire<EcranDispenses>("/bureau/dispenses", { vue: vue() });
    if (n !== lecture) return;
    charge = false;
    if (e) poser(e);
  }
  function filtrer(g: GroupeDispense) {
    panneau = null;
    groupe = g;
    page = 1;
    refus = "";
    relire();
  }
  function chercher() {
    panneau = null;
    clearTimeout(minuterie);
    page = 1;
    // Le moteur ouvre le premier groupe où l'élève se trouve.
    groupe = null;
    minuterie = setTimeout(relire, 250);
  }
  function effacer() {
    panneau = null;
    texte = classe = "";
    groupe = null;
    page = 1;
    relire();
  }
  function aller(p: number) {
    panneau = null;
    page = p;
    relire();
  }

  async function ouvrir() {
    refus = recherche = matiere = debut = fin = motif = justificatif = "";
    eleve = null;
    trouves = [];
    cherche = false;
    panneau = null;
    formulaire = true;
    await tick();
    document.querySelector<HTMLElement>("#eleve-dispense")?.focus();
  }
  function chercherEleve() {
    clearTimeout(minuterieEleve);
    cherche = false;
    const t = recherche.trim();
    if (t.length < 2) {
      trouves = [];
      return;
    }
    minuterieEleve = setTimeout(async () => {
      const l = (await lire<EleveADispenser[]>("/bureau/dispenses/chercher", { texte: t })) ?? [];
      if (t !== recherche.trim()) return;
      trouves = l;
      cherche = true;
    }, 200);
  }
  async function choisir(t: EleveADispenser) {
    eleve = t;
    matiere = "";
    debut = t.debut;
    fin = "";
    recherche = "";
    trouves = [];
    await tick();
    document.querySelector<HTMLElement>("#matiere-dispense")?.focus();
  }
  async function ouvrirPanneau(l: LigneDispense, quoi: "modifier" | "retirer") {
    refus = "";
    debut = l.date_debut;
    fin = l.date_fin;
    motif = l.motif;
    justificatif = l.justificatif_code;
    panneau = { dispense: l.dispense, quoi };
    await tick();
    document.querySelector<HTMLElement>(quoi === "modifier" ? "#fin-modifiee" : ".dispense-panneau .principal")?.focus();
  }

  async function agir(chemin: string, corps: object): Promise<boolean> {
    envoi = true;
    refus = "";
    lecture++;
    clearTimeout(minuterie);
    charge = false;
    try {
      poser(await moteur.appeler<EcranDispenses>(chemin, corps));
      panneau = null;
      return true;
    } catch (err) {
      if (finie(err)) sessionFinie();
      else refus = phrase(err);
      return false;
    } finally {
      envoi = false;
    }
  }
  const details = () => ({ date_debut: debut, date_fin: fin, motif: motif.trim(), justificatif });
  // Le moteur rend la liste entière, au groupe où se trouve la dispense : les filtres tombent.
  function sansFiltres() {
    texte = classe = "";
  }
  async function accorder() {
    if (!eleve) return;
    const demande = { inscription: eleve.inscription, matiere, ...details() };
    if (await agir("/bureau/dispenses/accorder", { demande })) {
      formulaire = false;
      sansFiltres();
    }
  }
  async function decider(l: LigneDispense) {
    if (panneau?.quoi === "retirer") {
      await agir("/bureau/dispenses/retirer", { vue: vue(), dispense: l.dispense, version: l.version });
    } else if (await agir("/bureau/dispenses/modifier", { dispense: l.dispense, version: l.version, demande: details() })) {
      sansFiltres();
    }
  }
</script>

{#if v}
  <header class="bandeau">
    <div>
      <h1>{v.titre}</h1>
      <p><ShieldCheck size={17} /><span>{v.resume}</span></p>
    </div>
    {#if !v.bloque}
      <button class="principal bandeau-bouton" onclick={ouvrir}><Plus size={18} /> Dispenser un élève</button>
    {/if}
  </header>

  {#if v.bloque}
    <div class="vide"><Info size={34} /><p>{v.bloque}</p></div>
  {:else}
    {#if formulaire}{@render accord()}{/if}

    <ul class="cartes-filtre cartes-suivi" aria-label="Filtres">
      {#each v.cartes as c (c.groupe)}
        <li>
          <button class={["carte-filtre", c.ton, c.actif && "actif"]} aria-pressed={c.actif} onclick={() => filtrer(c.groupe)}>
            <span class="carte-filtre-tete">
              {#if c.groupe === "en_cours"}<ShieldCheck size={17} />{:else if c.groupe === "a_noter"}<NotebookPen size={17} />{:else if c.groupe === "a_venir"}<CalendarClock size={17} />{:else}<History size={17} />{/if}
              {c.titre}
            </span>
            <span class="carte-filtre-nombre">{c.nombre}</span>
            <span class="carte-filtre-detail">{c.detail}</span>
          </button>
        </li>
      {/each}
    </ul>

    {#if v.fait}<Fait texte={v.fait} de={v} />{/if}
    {#if v.a_savoir}<div class="indispo-savoir absent-savoir"><TriangleAlert size={18} /><span>{v.a_savoir}</span></div>{/if}
    {#if refus && !panneau && !formulaire}<Refus message={refus} />{/if}

    <section class={["feuille liste-suivi", charge && "charge"]}>
      <div class="outils">
        <label class="saisie outil-recherche">
          <Search size={18} />
          <input bind:value={texte} oninput={chercher} placeholder="Chercher un élève" autocomplete="off" aria-label="Chercher" />
        </label>
        {#if v.classes.length > 1 || classe}
          <label class="saisie outil-classe">
            <select bind:value={classe} onchange={() => { page = 1; groupe = null; relire(); }} aria-label="Classe">
              <option value="">Toutes les classes</option>
              {#each v.classes as c (c.classe)}<option value={c.classe}>{c.libelle}</option>{/each}
            </select>
          </label>
        {/if}
        {#if v.filtre}<button class="lien effacer" onclick={effacer}><FilterX size={16} /> Effacer</button>{/if}
      </div>

      {#if v.vide}
        <div class="vide-liste">
          {#if v.filtre}<SearchX size={34} />{:else}<ShieldCheck size={34} />{/if}
          <p>{v.vide}</p>
          {#if v.filtre}<button class="secondaire" onclick={effacer}>Effacer les filtres</button>{/if}
        </div>
      {:else}
        <ul class="absent-lignes" aria-label="Dispenses">
          {#each v.lignes as l (l.dispense)}
            <li class="absent-ligne dispense-ligne">
              <div class="absent-tete">
                <span class="ev-texte">
                  <span class="dispense-qui"><strong>{l.nom}</strong> <span class="doux">{l.classe}</span></span>
                  <span class="absent-quand"><BookOpen size={15} /> {l.matiere}</span>
                  <span class="absent-quand"><CalendarDays size={15} /> {l.quand}{#if l.reste}<span class="doux">· {l.reste}</span>{/if}</span>
                  <span class="doux absent-quoi">
                    <span><TextQuote size={14} /> {l.motif}</span>
                    <span><Paperclip size={14} /> {l.justificatif}</span>
                    {#if l.notes}<span><NotebookPen size={14} /> {l.notes}</span>{/if}
                  </span>
                  {#if l.a_noter}<span class="absent-cours a-regler"><TriangleAlert size={15} /> {l.a_noter}</span>{/if}
                </span>
                <span class={["pastille", l.ton]}>{l.etat}</span>
              </div>
              {#if panneau?.dispense !== l.dispense}
                <div class="absent-actions">
                  {#if l.a_noter && v.peut_noter}
                    <button class="principal" disabled={envoi} onclick={() => agir("/bureau/dispenses/noter", { vue: vue(), dispense: l.dispense })}><Check size={16} /> Passer en « dispensé »</button>
                  {/if}
                  <button class="secondaire" onclick={() => ouvrirPanneau(l, "modifier")}><PenLine size={16} /> Modifier</button>
                  <button class="lien danger" onclick={() => ouvrirPanneau(l, "retirer")}><Trash size={15} /> Retirer</button>
                </div>
              {:else}
                {@render decision(l)}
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

{#snippet decision(l: LigneDispense)}
  <form
    class="panneau-suivi absent-panneau dispense-panneau"
    onsubmit={(e) => {
      e.preventDefault();
      decider(l);
    }}
  >
    {#if panneau?.quoi === "retirer"}
      <h3>Accordée par erreur ? Si elle finit plus tôt, choisir plutôt « Modifier ».</h3>
    {:else}
      <div class="suivi-champs">
        <span>
          <label for="debut-modifie">Du</label>
          <input id="debut-modifie" type="date" bind:value={debut} />
        </span>
        <span>
          <label for="fin-modifiee">Au</label>
          <input id="fin-modifiee" type="date" min={debut} bind:value={fin} />
        </span>
        <span>
          <label for="motif-modifie">Motif</label>
          <input id="motif-modifie" bind:value={motif} autocomplete="off" />
        </span>
        <span>
          <label for="piece-modifiee">Justificatif</label>
          <select id="piece-modifiee" bind:value={justificatif}>
            {#each v!.justificatifs as j (j.code)}<option value={j.code}>{j.libelle}</option>{/each}
          </select>
        </span>
      </div>
    {/if}
    {#if refus}<Refus message={refus} />{/if}
    <div class="panneau-actions">
      <button type="button" class="secondaire" onclick={() => { panneau = null; refus = ""; }}><X size={16} /> Annuler</button>
      <button class={["principal", panneau?.quoi === "retirer" && "danger"]} disabled={envoi || !complet}>
        {#if panneau?.quoi === "retirer"}<Trash size={16} /> Oui, retirer{:else}<Check size={16} /> Enregistrer{/if}
      </button>
    </div>
  </form>
{/snippet}

{#snippet accord()}
  <Fenetre fermer={() => { formulaire = false; refus = ""; }}>
    <form
      class="formulaire incident-form indispo-form"
      onsubmit={(e) => {
        e.preventDefault();
        if (pret) accorder();
      }}
    >
      <header class="entete">
        <span class="pastille-icone"><ShieldCheck size={24} /></span>
        <div>
          <h1>Dispenser un élève</h1>
          <p>Une note « dispensé » ne compte pas dans la moyenne.</p>
        </div>
      </header>
      <div class="corps incident-corps">
        <span class="etiquette incident-etiquette"><UserRound size={16} /> L'élève</span>
        {#if eleve}
          <div class="ecrire-eleve">
            <span>{eleve.libelle}</span>
            <button type="button" class="lien" onclick={() => (eleve = null)}>Changer</button>
          </div>
        {:else}
          <div class="ecrire-recherche">
            <span class="saisie">
              <Search size={18} />
              <input id="eleve-dispense" bind:value={recherche} oninput={chercherEleve} placeholder="Nom ou matricule" autocomplete="off" aria-label="Chercher un élève" />
            </span>
            {#if trouves.length}
              <ul class="ecrire-trouves">
                {#each trouves as t (t.inscription)}<li><button type="button" onclick={() => choisir(t)}>{t.libelle}</button></li>{/each}
              </ul>
            {:else if cherche}
              <span class="doux">Aucun élève inscrit ne porte ce nom.</span>
            {/if}
          </div>
        {/if}

        {#if eleve?.empeche}
          <div class="indispo-savoir absent-savoir"><TriangleAlert size={18} /><span>{eleve.empeche}</span></div>
        {:else if eleve}
          <label class="etiquette" for="matiere-dispense">Matière</label>
          <span class="saisie">
            <BookOpen size={18} />
            <select id="matiere-dispense" bind:value={matiere}>
              <option value="" disabled>Choisir…</option>
              {#each eleve.matieres as m (m.code)}<option value={m.code}>{m.libelle}</option>{/each}
            </select>
          </span>

          <div class="deux">
            <span>
              <label class="etiquette" for="dispense-du">Du</label>
              <span class="saisie"><CalendarDays size={18} /><input id="dispense-du" type="date" min={eleve.premier_jour} max={eleve.dernier_jour} bind:value={debut} /></span>
            </span>
            <span>
              <label class="etiquette" for="dispense-au">Au</label>
              <span class="saisie"><CalendarDays size={18} /><input id="dispense-au" type="date" min={debut} max={eleve.dernier_jour} bind:value={fin} /></span>
            </span>
          </div>
          <div class="ecrire-publics" role="group" aria-label="Fin proposée">
            {#each eleve.fins as f (f.date)}
              <button type="button" class={["ecrire-public", fin === f.date && "actif"]} aria-pressed={fin === f.date} onclick={() => (fin = f.date)}>{f.libelle}</button>
            {/each}
          </div>

          <div class="deux">
            <span>
              <label class="etiquette" for="dispense-motif">Motif</label>
              <span class="saisie"><TextQuote size={18} /><input id="dispense-motif" bind:value={motif} placeholder="Bras cassé, asthme…" autocomplete="off" /></span>
            </span>
            <span>
              <label class="etiquette" for="dispense-piece">Justificatif présenté</label>
              <span class="saisie">
                <Paperclip size={18} />
                <select id="dispense-piece" bind:value={justificatif}>
                  <option value="" disabled>Choisir…</option>
                  {#each v!.justificatifs as j (j.code)}<option value={j.code}>{j.libelle}</option>{/each}
                </select>
              </span>
            </span>
          </div>
        {/if}

        {#if refus}<Refus message={refus} />{/if}
        <div class="panneau-actions">
          <button type="button" class="secondaire" disabled={envoi} onclick={() => { formulaire = false; refus = ""; }}><X size={16} /> Annuler</button>
          <button class="principal" disabled={!pret || envoi}>{envoi ? "…" : "Accorder la dispense"}</button>
        </div>
      </div>
    </form>
  </Fenetre>
{/snippet}
