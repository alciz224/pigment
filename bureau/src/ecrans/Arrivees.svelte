<script lang="ts">
  // « Recevoir un élève transféré » (B50, D-110) : le fichier de l'ancienne école ou le code de
  // l'exeat, ce que le dossier contient avant d'enregistrer, puis sa fiche avec ce qui reste à
  // faire. Le moteur lit le dossier, reconnaît l'élève, propose et rédige tout.
  import { onMount, tick } from "svelte";
  import { moteur, phrase, sessionFinie as finie } from "../lib/moteur";
  import type { EcranArrivees, FeuilleArrivee, FicheArrivee, GroupeArrivee, Reception } from "../lib/types";
  import Refus from "../composants/Refus.svelte";
  import Fait from "../composants/Fait.svelte";
  import Fenetre from "../composants/Fenetre.svelte";
  import Contact, { contactVide, tuteurDe } from "../composants/Contact.svelte";
  import DoorOpen from "@lucide/svelte/icons/door-open";
  import CircleCheck from "@lucide/svelte/icons/circle-check";
  import ClipboardList from "@lucide/svelte/icons/clipboard-list";
  import FileUp from "@lucide/svelte/icons/file-up";
  import Globe from "@lucide/svelte/icons/globe";
  import FileText from "@lucide/svelte/icons/file-text";
  import Hash from "@lucide/svelte/icons/hash";
  import History from "@lucide/svelte/icons/history";
  import Layers from "@lucide/svelte/icons/layers";
  import UserRound from "@lucide/svelte/icons/user-round";
  import UserPlus from "@lucide/svelte/icons/user-plus";
  import School from "@lucide/svelte/icons/school";
  import CalendarDays from "@lucide/svelte/icons/calendar-days";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import FolderOpen from "@lucide/svelte/icons/folder-open";
  import Info from "@lucide/svelte/icons/info";
  import Phone from "@lucide/svelte/icons/phone";
  import Plus from "@lucide/svelte/icons/plus";
  import RefreshCw from "@lucide/svelte/icons/refresh-cw";
  import Search from "@lucide/svelte/icons/search";
  import SearchX from "@lucide/svelte/icons/search-x";
  import FilterX from "@lucide/svelte/icons/filter-x";
  import Undo from "@lucide/svelte/icons/undo-2";
  import Check from "@lucide/svelte/icons/check";
  import Eye from "@lucide/svelte/icons/eye";
  import X from "@lucide/svelte/icons/x";
  import ChevronLeft from "@lucide/svelte/icons/chevron-left";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";

  let {
    lire,
    ouvrir,
    visibles,
    sessionFinie,
  }: {
    lire: <T>(chemin: string, corps?: object) => Promise<T | null>;
    ouvrir: (ecran: string, inscription?: string, eleve?: string) => void;
    visibles: string[];
    sessionFinie: () => void;
  } = $props();

  let v = $state<EcranArrivees | null>(null);
  let groupe = $state<GroupeArrivee | null>(null);
  let texte = $state("");
  let classe = $state("");
  let page = $state(1);
  let charge = $state(false);
  let refus = $state("");
  let envoi = $state(false);
  let fait = $state<{ texte: string } | null>(null);

  // Recevoir.
  let formulaire = $state(false);
  let source = $state<"code" | "papier" | null>(null);
  let choix = $state<HTMLInputElement>();
  let code = $state("");
  let nom = $state("");
  let feuille = $state<FeuilleArrivee | null>(null);
  let connu = $state<string | null>(null);
  let niveau = $state("");
  let serie = $state("");
  let date = $state("");
  let contact = $state(contactVide());

  // La fiche d'une arrivée.
  let fiche = $state<FicheArrivee | null>(null);
  let retire = $state(false);
  let ajoute = $state(false);

  let lecture = 0;
  // Une réponse qui arrive après la fermeture ne rouvre rien.
  let fenetre = 0;
  let minuterie: ReturnType<typeof setTimeout> | undefined;

  const vue = () => ({ groupe, texte: texte.trim() || null, classe: classe || null, page });
  const semblable = $derived(feuille?.semblables.find((s) => s.eleve === connu));
  // Déjà inscrit ici : sa place ne change pas.
  const place = $derived(!!feuille?.rejoint || !!semblable?.inscrit);
  const niveauChoisi = $derived(feuille?.niveaux.find((n) => n.code === niveau));
  const cycles = $derived([...new Set(feuille?.niveaux.map((n) => n.cycle) ?? [])]);
  const pret = $derived(
    !!feuille?.annee && !feuille.empeche && (place || (!!niveau && (!niveauChoisi?.series.length || !!serie) && !!date)),
  );

  onMount(relire);

  function poser(e: EcranArrivees) {
    v = e;
    page = e.page;
    groupe = e.cartes.find((c) => c.actif)?.groupe ?? null;
    if (e.fait) fait = { texte: e.fait };
  }
  async function relire() {
    const n = ++lecture;
    charge = true;
    const e = await lire<EcranArrivees>("/bureau/arrivees", { vue: vue() });
    if (n !== lecture) return;
    charge = false;
    if (e) poser(e);
  }
  function filtrer(g: GroupeArrivee) {
    groupe = g;
    page = 1;
    refus = "";
    relire();
  }
  function chercher() {
    clearTimeout(minuterie);
    page = 1;
    minuterie = setTimeout(relire, 250);
  }
  function effacer() {
    texte = classe = "";
    page = 1;
    relire();
  }
  function aller(p: number) {
    page = p;
    relire();
  }

  // Un appel qui peut être refusé dans une fenêtre ouverte : le refus s'y montre.
  async function essayer<T>(chemin: string, corps: object): Promise<T | null> {
    const ici = fenetre;
    envoi = true;
    refus = "";
    try {
      return await moteur.appeler<T>(chemin, corps);
    } catch (err) {
      if (finie(err)) sessionFinie();
      else if (ici === fenetre) refus = phrase(err);
      return null;
    } finally {
      envoi = false;
    }
  }
  // Une écriture : la liste relue d'abord, et plus aucune lecture d'avant ne la remplace.
  async function ecrire(chemin: string, corps: object): Promise<EcranArrivees | null> {
    lecture++;
    clearTimeout(minuterie);
    charge = false;
    const e = await essayer<EcranArrivees>(chemin, { vue: vue(), ...corps });
    if (e) poser(e);
    return e;
  }

  function fermer() {
    fenetre++;
    formulaire = false;
    feuille = null;
    fiche = null;
    source = null;
    retire = ajoute = false;
    refus = "";
  }
  function commencer() {
    fermer();
    fait = null;
    code = nom = "";
    contact = contactVide();
    formulaire = true;
  }
  async function parCode() {
    source = "code";
    refus = "";
    await tick();
    document.querySelector<HTMLElement>("#arrivee-code")?.focus();
  }

  function montrer(f: FeuilleArrivee) {
    feuille = f;
    connu = null;
    niveau = f.niveau;
    serie = f.serie;
    date = f.date;
    source = null;
  }
  async function preparer(dossier: string, annee: string | null = null) {
    const ici = fenetre;
    const f = await essayer<FeuilleArrivee>("/bureau/arrivees/preparer", { dossier, annee });
    if (f && ici === fenetre) montrer(f);
  }
  async function demander() {
    const ici = fenetre;
    const f = await essayer<FeuilleArrivee>("/bureau/arrivees/par_code", { code, nom });
    if (f && ici === fenetre) montrer(f);
  }
  async function choisir(e: Event & { currentTarget: HTMLInputElement }) {
    const champ = e.currentTarget;
    const f = champ.files?.[0];
    if (!f || !v) return;
    source = null;
    refus = "";
    if (f.size > v.taille_max) {
      refus = v.trop_gros;
      champ.value = "";
      return;
    }
    try {
      await preparer(await f.text());
    } catch {
      refus = "Ce fichier ne s'ouvre pas : le copier sur l'ordinateur, puis le choisir à nouveau.";
    } finally {
      champ.value = "";
    }
  }

  async function recevoir() {
    if (!feuille || !pret) return;
    const e = await ecrire("/bureau/arrivees/recevoir", {
      demande: {
        dossier: feuille.dossier,
        annee: feuille.annee,
        connu,
        niveau: place ? null : niveau,
        serie: place ? null : serie || null,
        date: place ? null : date,
        tuteur: place ? null : tuteurDe(contact),
      },
    });
    if (e) {
      fermer();
      if (e.ouvrir) voir(e.ouvrir);
    }
  }

  async function voir(reception: Reception) {
    const ici = fenetre;
    const f = await essayer<FicheArrivee>("/bureau/arrivees/voir", { reception });
    if (!f || ici !== fenetre) return;
    formulaire = false;
    feuille = null;
    retire = ajoute = false;
    fiche = f;
  }
  async function retirer() {
    if (fiche && (await ecrire("/bureau/arrivees/retirer", { reception: fiche.reception }))) fermer();
  }
  // Le contrôle ne porte que sur un exeat.
  const exeat = (f: FicheArrivee) => ("exeat" in f.reception ? f.reception.exeat : null);
  async function noterVu(f: FicheArrivee, vu: boolean) {
    fait = null;
    const ici = fenetre;
    if ((await ecrire("/bureau/arrivees/vu", { exeat: exeat(f), vu })) && ici === fenetre) voir(f.reception);
  }
  async function reprendre(f: FicheArrivee) {
    fait = null;
    const ici = fenetre;
    const e = await ecrire("/bureau/arrivees/reprendre", { exeat: exeat(f) });
    if (e?.ouvrir && ici === fenetre) voir(e.ouvrir);
  }
  async function ajouterContact(f: FicheArrivee) {
    const ici = fenetre;
    const dit = await essayer<string>("/bureau/eleves/contact", { inscription: f.inscription, tuteur: tuteurDe(contact) });
    if (!dit) return;
    relire();
    fait = { texte: dit };
    contact = contactVide();
    if (ici === fenetre) voir(f.reception);
  }
</script>

{#if v}
  <header class="bandeau">
    <div>
      <h1>{v.titre}</h1>
      <p><School size={17} /><span>{v.resume}</span></p>
    </div>
    {#if v.peut_recevoir}
      <button class="principal bandeau-bouton" onclick={commencer}><Plus size={18} /> Recevoir un élève</button>
    {/if}
  </header>

  {#if v.bloque}
    <div class="vide"><Info size={34} /><p>{v.bloque}</p></div>
  {:else}
    {#if formulaire}{@render arrivee()}{:else if fiche}{@render recue(fiche)}{/if}

    <ul class="cartes-filtre cartes-suivi" aria-label="Filtres">
      {#each v.cartes as c (c.groupe)}
        <li>
          <button class={["carte-filtre", c.ton, c.actif && "actif"]} aria-pressed={c.actif} onclick={() => filtrer(c.groupe)}>
            <span class="carte-filtre-tete">
              {#if c.groupe === "a_completer"}<ClipboardList size={17} />{:else if c.groupe === "a_verifier"}<TriangleAlert size={17} />{:else}<School size={17} />{/if}
              {c.titre}
            </span>
            <span class="carte-filtre-nombre">{c.nombre}</span>
            <span class="carte-filtre-detail">{c.detail}</span>
          </button>
        </li>
      {/each}
    </ul>

    {#if fait && !fiche && !formulaire}<Fait texte={fait.texte} de={fait} />{/if}
    {#if refus && !formulaire && !fiche}<Refus message={refus} />{/if}

    <section class={["feuille liste-suivi", charge && "charge"]}>
      <div class="outils">
        <label class="saisie outil-recherche">
          <Search size={18} />
          <input bind:value={texte} oninput={chercher} placeholder="Nom, matricule ou ancienne école" autocomplete="off" aria-label="Chercher" />
        </label>
        {#if v.classes.length > 1 || classe}
          <label class="saisie outil-classe">
            <School size={18} />
            <select bind:value={classe} onchange={() => { page = 1; relire(); }} aria-label="Classe">
              <option value="">Toutes les classes</option>
              {#each v.classes as c (c.classe)}<option value={c.classe}>{c.libelle}</option>{/each}
            </select>
          </label>
        {/if}
        {#if v.filtre}<button class="lien effacer" onclick={effacer}><FilterX size={16} /> Effacer</button>{/if}
      </div>

      {#if v.vide}
        <div class="vide-liste">
          {#if v.filtre}<SearchX size={34} />{:else}<School size={34} />{/if}
          <p>{v.vide}</p>
          {#if v.filtre}<button class="secondaire" onclick={effacer}>Effacer les filtres</button>{/if}
        </div>
      {:else}
        <ul class="absent-lignes" aria-label="Arrivées">
          {#each v.lignes as l (Object.values(l.reception)[0])}
            <li>
              <button class="depart-ligne" disabled={envoi} onclick={() => { fait = null; voir(l.reception); }}>
                <span class="ev-texte">
                  <span class="dispense-qui"><strong>{l.nom_affiche}</strong> <span class="doux">{l.detail}</span></span>
                  <span class="absent-quand"><CalendarDays size={15} /> {l.quand}</span>
                </span>
                <span class={["pastille", l.ton]}>{l.etat}</span>
                <ChevronRight size={18} />
              </button>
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

{#snippet arrivee()}
  <Fenetre {fermer}>
    <input class="cache" type="file" accept=".json,application/json" bind:this={choix} onchange={choisir} tabindex="-1" aria-label="Le fichier du dossier" />
    <form
      class="formulaire incident-form"
      onsubmit={(e) => {
        e.preventDefault();
        if (envoi) return;
        if (feuille) recevoir();
        else if (source === "code") demander();
      }}
    >
      <header class="entete">
        <span class="pastille-icone"><DoorOpen size={24} /></span>
        <div>
          <h1>Recevoir un élève</h1>
          <p>Rien n'est enregistré avant votre accord.</p>
        </div>
      </header>
      <div class="corps incident-corps">
        {#if feuille}{@render apercu(feuille)}{:else}{@render origine()}{/if}

        {#if refus}<Refus message={refus} />{/if}
        <div class="panneau-actions">
          <button type="button" class="secondaire" disabled={envoi} onclick={fermer}><X size={16} /> Fermer</button>
          {#if feuille?.deja}
            <button type="button" class="principal" disabled={envoi} onclick={() => voir(feuille!.deja!)}><FolderOpen size={16} /> Voir son dossier</button>
          {:else if feuille && !feuille.empeche}
            <button class="principal" disabled={!pret || envoi}>
              {#if envoi}…{:else if place}<Check size={16} /> Ajouter le dossier{:else}<UserPlus size={16} /> Inscrire l'élève{/if}
            </button>
          {:else if !feuille && source === "code"}
            <button class="principal" disabled={envoi || !code.trim() || !nom.trim()}>{#if envoi}…{:else}<Search size={16} /> Chercher le dossier{/if}</button>
          {:else if !feuille && source === "papier" && visibles.includes("eleves.inscrire")}
            <button type="button" class="principal" onclick={() => ouvrir("eleves.inscrire")}><UserPlus size={16} /> Inscrire un élève</button>
          {/if}
        </div>
      </div>
    </form>
  </Fenetre>
{/snippet}

{#snippet origine()}
  <span class="etiquette incident-etiquette" id="arrivee-source">Que remet la famille ?</span>
  <div class="annee-modes depart-raisons" role="radiogroup" aria-labelledby="arrivee-source">
    <button type="button" class="annee-mode" role="radio" aria-checked="false" disabled={envoi} onclick={() => { source = null; refus = ""; choix?.click(); }}>
      <strong><FileUp size={17} /> Le fichier du dossier</strong>
      <span>Sur une clé USB ou un téléphone.</span>
    </button>
    <button type="button" class={["annee-mode", source === "code" && "choisie"]} role="radio" aria-checked={source === "code"} disabled={envoi || !!v?.sans_code} onclick={parCode}>
      <strong><Globe size={17} /> Le code de l'exeat</strong>
      <span>{v?.sans_code ?? "Le dossier arrive par Internet."}</span>
    </button>
    <button type="button" class={["annee-mode", source === "papier" && "choisie"]} role="radio" aria-checked={source === "papier"} disabled={envoi} onclick={() => { source = "papier"; refus = ""; }}>
      <strong><FileText size={17} /> Un papier, ou rien encore</strong>
      <span>L'élève commence, son dossier suivra.</span>
    </button>
  </div>
  {#if source === "code"}
    <div class="deux">
      <label class="champ">
        <span class="etiquette">Code de l'exeat</span>
        <span class="saisie"><Hash size={18} /><input id="arrivee-code" bind:value={code} maxlength="60" autocomplete="off" placeholder="TR-…" /></span>
      </label>
      <label class="champ">
        <span class="etiquette">Nom de famille de l'élève</span>
        <span class="saisie"><UserRound size={18} /><input id="arrivee-nom" bind:value={nom} maxlength="100" autocomplete="off" placeholder="BAH" /></span>
      </label>
    </div>
  {:else if source === "papier"}
    <div class="depart-dossier">
      <UserPlus size={19} />
      <div>
        <p>L'inscrire comme un nouvel élève, avec le nom et la date de naissance du papier.</p>
        <p>Quand son dossier arrive, le recevoir ici : il rejoint l'élève déjà inscrit.</p>
      </div>
    </div>
  {/if}
{/snippet}

{#snippet apercu(f: FeuilleArrivee)}
  <div class="ecrire-eleve">
    <span>{f.nom_affiche} <span class="doux">{f.identite}</span></span>
    <button type="button" class="lien" disabled={envoi} onclick={commencer}>Changer</button>
  </div>
  <dl class="etat-civil depart-lignes">
    {#each f.lignes as l, i (i)}<dt>{l.titre}</dt><dd>{l.texte}</dd>{/each}
  </dl>
  {#if f.contenu.length}
    <div class="depart-dossier">
      <FolderOpen size={19} />
      <div>{#each f.contenu as c, i (i)}<p>{c}</p>{/each}</div>
    </div>
  {/if}
  {#each f.signaux as s, i (i)}
    <div class="indispo-savoir absent-savoir depart-signal"><TriangleAlert size={18} /><span>{s}</span></div>
  {/each}
  {#if f.empeche}
    <div class="indispo-savoir absent-savoir depart-signal"><Info size={18} /><span>{f.empeche}</span></div>
  {:else}
    {#if f.annees.length > 1}
      <span class="etiquette incident-etiquette" id="arrivee-annee">Pour quelle année ?</span>
      <div class="annee-modes" role="radiogroup" aria-labelledby="arrivee-annee">
        {#each f.annees as a (a.annee)}
          <button type="button" class={["annee-mode", a.annee === f.annee && "choisie"]} role="radio" aria-checked={a.annee === f.annee} disabled={envoi} onclick={() => { if (a.annee !== f.annee) preparer(f.dossier, a.annee); }}>
            <strong>{a.libelle}</strong><span>{a.detail}</span>
          </button>
        {/each}
      </div>
    {/if}
    {#if f.rejoint}
      <div class="reinscription"><History size={20} /><span class="ev-texte"><span class="ev-titre">{f.rejoint}</span></span></div>
    {:else if semblable}
      <div class="reinscription">
        <History size={20} />
        <span class="ev-texte"><span class="ev-titre">{semblable.nom_affiche} <span class="doux">{semblable.detail}</span></span><span>{semblable.choisi}</span></span>
        <button type="button" class="lien" onclick={() => (connu = null)} aria-label="Ce n'est pas cet élève"><X size={18} /></button>
      </div>
    {:else if f.semblables.length}
      <div class="semblables" role="region" aria-label="Déjà dans l'école">
        <p class="semblables-titre"><History size={16} /> Déjà dans l'école ?</p>
        {#each f.semblables as s (s.eleve)}
          <div class="semblable">
            <span class="ev-texte"><span class="ev-titre">{s.nom_affiche}</span><span class="doux">{s.detail}</span></span>
            <button type="button" class="secondaire" onclick={() => (connu = s.eleve)}>C'est cet élève</button>
          </div>
        {/each}
      </div>
    {/if}
    {#if !place}
      <div class="deux">
        <label class="champ">
          <span class="etiquette">Niveau ici</span>
          <span class="saisie"><Layers size={18} />
            <select id="arrivee-niveau" bind:value={niveau} onchange={() => (serie = "")}>
              <option value="" disabled>Choisir le niveau</option>
              {#each cycles as c}
                <optgroup label={c}>
                  {#each f.niveaux.filter((n) => n.cycle === c) as n (n.code)}<option value={n.code}>{n.libelle}</option>{/each}
                </optgroup>
              {/each}
            </select>
          </span>
          {#if niveauChoisi}<small class="doux">Cette année : {niveauChoisi.effectif}</small>{/if}
        </label>
        {#if niveauChoisi?.series.length}
          <label class="champ">
            <span class="etiquette">Série</span>
            <span class="saisie"><select id="arrivee-serie" bind:value={serie}>
              <option value="" disabled>Choisir la série</option>
              {#each niveauChoisi.series as s (s.code)}<option value={s.code}>{s.libelle}</option>{/each}
            </select></span>
          </label>
        {/if}
        <label class="champ">
          <span class="etiquette">Premier jour ici</span>
          <span class="saisie"><CalendarDays size={18} /><input id="arrivee-date" type="date" min={f.date_min} max={f.date_max} bind:value={date} /></span>
        </label>
      </div>
      {#if f.liens.length}
        <span class="etiquette incident-etiquette"><Phone size={16} /> La personne à appeler <span class="facultatif">peut attendre</span></span>
        <Contact liens={f.liens} bind:contact />
      {/if}
    {/if}
  {/if}
{/snippet}

{#snippet controle(f: FicheArrivee, c: NonNullable<FicheArrivee["controle"]>)}
  <section class={["arrivee-controle", c.ton]} aria-label="Contrôle du dossier">
    <h2><TriangleAlert size={18} /> {c.titre}</h2>
    <ul>{#each c.lignes as l, i (i)}<li>{l}</li>{/each}</ul>
    <div class="arrivee-controle-actions">
      <button type="button" class="secondaire" disabled={envoi} onclick={() => noterVu(f, !c.vu)}>{#if c.vu}<Undo size={16} /> À revoir{:else}<Eye size={16} /> C'est vu{/if}</button>
      {#if c.peut_reprendre}<button type="button" class="secondaire" disabled={envoi} onclick={() => reprendre(f)}><RefreshCw size={16} /> Prendre le dossier de l'ancienne école</button>{/if}
    </div>
  </section>
{/snippet}

{#snippet recue(f: FicheArrivee)}
  <Fenetre {fermer}>
    <form class="formulaire incident-form" onsubmit={(e) => { e.preventDefault(); if (ajoute && !envoi && tuteurDe(contact)) ajouterContact(f); }}>
      <header class="entete">
        <span class="pastille-icone"><School size={24} /></span>
        <div>
          <h1>{f.nom_affiche}</h1>
          <p>{f.detail}</p>
        </div>
      </header>
      <div class="corps incident-corps">
        {#if fait && !retire}<p class="depart-fait" role="status"><CircleCheck size={18} /> {fait.texte}</p>{/if}
        <div><span class={["pastille", f.ton]}>{f.etat}</span></div>

        {#if f.controle}{@render controle(f, f.controle)}{/if}

        {#if f.reste.length}
          <ul class="arrivee-reste" aria-label="Ce qui reste à faire">
            {#each f.reste as r (r.texte)}
              <li>
                <ClipboardList size={18} /><span>{r.texte}</span>
                {#if r.bouton && !r.ecran && !ajoute}
                  <button type="button" class="secondaire" disabled={envoi} onclick={async () => { ajoute = true; retire = false; refus = ""; await tick(); document.querySelector<HTMLElement>("#contact-nom")?.focus(); }}><Plus size={16} /> {r.bouton}</button>
                {:else if r.bouton && r.ecran && visibles.includes(r.ecran)}
                  <button type="button" class="secondaire" onclick={() => ouvrir(r.ecran!)}>{r.bouton} <ChevronRight size={16} /></button>
                {/if}
              </li>
            {/each}
          </ul>
          {#if ajoute}<Contact liens={f.liens} bind:contact />{/if}
        {/if}

        {#if !ajoute}
          <dl class="etat-civil depart-lignes">
            {#each f.lignes as l, i (i)}<dt>{l.titre}</dt><dd>{l.texte}</dd>{/each}
            {#if f.absences}<dt>Absences</dt><dd>{f.absences}</dd>{/if}
          </dl>
          {#if f.bulletins.length}
            <h2 class="arrivee-titre">Ses bulletins</h2>
            <dl class="etat-civil depart-lignes">
              {#each f.bulletins as b, i (i)}<dt>{b.titre}</dt><dd>{b.texte}</dd>{/each}
            </dl>
          {/if}
          {#if f.aide_notes}
            <h2 class="arrivee-titre">Ses notes <span class="doux">{f.aide_notes}</span></h2>
            {#if f.matieres.length}
              <dl class="etat-civil depart-lignes">
                {#each f.matieres as m, i (i)}<dt>{m.titre}</dt><dd>{m.texte}{#if m.hors}<span class="pastille neutre">pas au programme ici</span>{/if}</dd>{/each}
              </dl>
            {/if}
          {/if}
          {#if retire && f.retirer}<div class="annulation"><span>{f.retirer}</span></div>{/if}
        {/if}

        {#if refus}<Refus message={refus} />{/if}
        <div class="panneau-actions">
          {#if ajoute}
            <button type="button" class="secondaire" disabled={envoi} onclick={() => { ajoute = false; refus = ""; }}><X size={16} /> Annuler</button>
            <button class="principal" disabled={envoi || !tuteurDe(contact)}><Check size={16} /> Ajouter ce contact</button>
          {:else if retire && f.retirer}
            <button type="button" class="secondaire" disabled={envoi} onclick={() => { retire = false; refus = ""; }}><X size={16} /> Non, garder</button>
            <button type="button" class="principal danger" disabled={envoi} onclick={retirer}><Undo size={16} /> Retirer le dossier</button>
          {:else}
            {#if f.retirer}<button type="button" class="lien danger depart-annuler" disabled={envoi} onclick={() => { retire = true; refus = ""; }}><Undo size={16} /> Retirer le dossier</button>{/if}
            {#if visibles.includes("eleves.fiche")}<button type="button" class="secondaire" onclick={() => ouvrir("eleves.fiche", undefined, f.eleve)}><UserRound size={16} /> Voir l'élève</button>{/if}
            <button type="button" class="principal" onclick={fermer}><Check size={16} /> C'est bon</button>
          {/if}
        </div>
      </div>
    </form>
  </Fenetre>
{/snippet}
