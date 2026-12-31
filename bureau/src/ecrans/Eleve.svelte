<script lang="ts">
  // « Élèves » (B6, D-064) puis « Fiche de l'élève » (B5, D-063) : la liste de l'année (cartes
  // de filtre, recherche, classe, pages), puis la fiche — identité, ce qui demande attention,
  // tuteurs, années dans l'école. Tout le texte vient du moteur ; une pastille ouvre son écran
  // s'il est dans le menu.
  import { onMount, tick } from "svelte";
  import { moteur, phrase, sessionFinie as finie } from "../lib/moteur";
  import type { FicheEleve, Groupe, ListeEleves } from "../lib/types";
  import Search from "@lucide/svelte/icons/search";
  import ArrowLeft from "@lucide/svelte/icons/arrow-left";
  import Phone from "@lucide/svelte/icons/phone";
  import Users from "@lucide/svelte/icons/users";
  import Award from "@lucide/svelte/icons/award";
  import History from "@lucide/svelte/icons/history";
  import IdCard from "@lucide/svelte/icons/id-card";
  import Wallet from "@lucide/svelte/icons/wallet";
  import Receipt from "@lucide/svelte/icons/receipt";
  import DoorOpen from "@lucide/svelte/icons/door-open";
  import Smartphone from "@lucide/svelte/icons/smartphone";
  import CalendarX from "@lucide/svelte/icons/calendar-x";
  import ShieldAlert from "@lucide/svelte/icons/shield-alert";
  import Star from "@lucide/svelte/icons/star";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import CircleCheck from "@lucide/svelte/icons/circle-check";
  import Zap from "@lucide/svelte/icons/zap";
  import ChevronLeft from "@lucide/svelte/icons/chevron-left";
  import GraduationCap from "@lucide/svelte/icons/graduation-cap";
  import FilterX from "@lucide/svelte/icons/filter-x";
  import SearchX from "@lucide/svelte/icons/search-x";
  import School from "@lucide/svelte/icons/school";
  import UserRound from "@lucide/svelte/icons/user-round";
  import UserRoundX from "@lucide/svelte/icons/user-round-x";
  import UsersRound from "@lucide/svelte/icons/users-round";
  import Plus from "@lucide/svelte/icons/plus";
  import Check from "@lucide/svelte/icons/check";
  import X from "@lucide/svelte/icons/x";
  import Avatar from "../composants/Avatar.svelte";
  import Fait from "../composants/Fait.svelte";
  import Fenetre from "../composants/Fenetre.svelte";
  import Refus from "../composants/Refus.svelte";
  import Contact, { contactVide, tuteurDe } from "../composants/Contact.svelte";

  let {
    lire,
    ouvrir,
    visibles,
    eleve,
    sessionFinie,
  }: {
    lire: <T>(chemin: string, corps?: object) => Promise<T | null>;
    // Ouvrir un autre écran, avec l'inscription de l'élève quand il en a besoin (la caisse).
    ouvrir: (ecran: string, inscription?: string) => void;
    // Les écrans du menu de la personne : une pastille n'ouvre que ceux-là (D-056).
    visibles: string[];
    // Ouvert depuis un autre écran (les impayés) : la fiche de cet élève s'ouvre aussitôt.
    eleve?: string;
    sessionFinie: () => void;
  } = $props();

  let texte = $state("");
  let groupe = $state<Groupe>("inscrits");
  let classe = $state("");
  let page = $state(1);
  let liste = $state<ListeEleves | null>(null);
  let charge = $state(false);
  let fiche = $state<FicheEleve | null>(null);
  let lecture = 0;
  let minuterie: ReturnType<typeof setTimeout> | undefined;
  // Un contact à ajouter (D-110).
  let ajoute = $state(false);
  let contact = $state(contactVide());
  let envoi = $state(false);
  let refus = $state("");
  let fait = $state<{ texte: string } | null>(null);

  onMount(async () => {
    if (eleve) await choisir(eleve);
    await relire();
    document.querySelector<HTMLInputElement>("#chercher")?.focus();
  });

  async function relire() {
    const n = ++lecture;
    charge = true;
    const l = await lire<ListeEleves>("/bureau/liste_eleves", {
      texte: texte.trim() || null,
      groupe,
      classe: classe || null,
      page,
    });
    if (n !== lecture) return;
    charge = false;
    if (l) {
      liste = l;
      page = l.page;
    }
  }

  function chercher() {
    clearTimeout(minuterie);
    page = 1;
    minuterie = setTimeout(relire, 250);
  }

  function filtrer(g: Groupe) {
    groupe = g;
    page = 1;
    relire();
  }

  function effacer() {
    texte = "";
    groupe = "inscrits";
    classe = "";
    page = 1;
    relire();
  }

  function aller(p: number) {
    page = p;
    relire();
  }

  async function choisir(eleve: string) {
    fait = null;
    const f = await lire<FicheEleve>("/bureau/fiche_eleve", { eleve });
    if (f) fiche = f;
  }

  async function ajouter() {
    fait = null;
    refus = "";
    contact = contactVide();
    ajoute = true;
    await tick();
    document.querySelector<HTMLElement>("#contact-nom")?.focus();
  }
  async function enregistrerContact() {
    const f = fiche;
    const tuteur = tuteurDe(contact);
    if (!f || !tuteur || envoi) return;
    envoi = true;
    refus = "";
    try {
      const dit = await moteur.appeler<string>("/bureau/eleves/contact", { inscription: f.inscription, tuteur });
      ajoute = false;
      if (fiche?.eleve === f.eleve) await choisir(f.eleve);
      fait = { texte: dit };
    } catch (err) {
      if (finie(err)) sessionFinie();
      else refus = phrase(err);
    } finally {
      envoi = false;
    }
  }

  // Retour à la liste : les filtres restent posés.
  async function autre() {
    fiche = null;
    await relire();
  }

  const iconesCartes: Record<Groupe, typeof Wallet> = {
    inscrits: UsersRound,
    filles: UserRound,
    garcons: UserRound,
    sans_classe: School,
    en_retard: Wallet,
    partis: UserRoundX,
  };

  const icones: Record<string, typeof Wallet> = {
    argent: Wallet,
    absences: CalendarX,
    incidents: ShieldAlert,
  };
</script>

{#if fiche}
  <header class="bandeau feuille fiche-tete">
    <div class="fiche-identite">
      <Avatar nom={fiche.nom_affiche} grand />
      <div>
        <h1>{fiche.nom_affiche}</h1>
        <p>
          {fiche.identite}{fiche.matricule ? ` · ${fiche.matricule}` : ""}
        </p>
        <p class="fiche-classe">
          {fiche.classe ? `${fiche.classe} · ${fiche.annee}` : fiche.annee}
          {#if fiche.situation}<span class="puce">{fiche.situation}</span>{/if}
        </p>
      </div>
    </div>
    <button class="retour" onclick={autre}><ArrowLeft size={17} /><span>Retour à la liste</span></button>
  </header>

  {#if fait}<Fait texte={fait.texte} de={fait} />{/if}
  {#if ajoute}
    <Fenetre fermer={() => (ajoute = false)}>
      <form class="formulaire incident-form" onsubmit={(e) => { e.preventDefault(); enregistrerContact(); }}>
        <header class="entete">
          <span class="pastille-icone"><Phone size={24} /></span>
          <div>
            <h1>Ajouter un contact</h1>
            <p>{fiche.nom_affiche}</p>
          </div>
        </header>
        <div class="corps incident-corps">
          <Contact liens={fiche.liens} bind:contact />
          {#if refus}<Refus message={refus} />{/if}
          <div class="panneau-actions">
            <button type="button" class="secondaire" disabled={envoi} onclick={() => (ajoute = false)}><X size={16} /> Fermer</button>
            <button class="principal" disabled={envoi || !tuteurDe(contact)}><Check size={16} /> Ajouter ce contact</button>
          </div>
        </div>
      </form>
    </Fenetre>
  {/if}

  {#if fiche.pastilles.length}
    <ul class="alertes-fiche">
      {#each fiche.pastilles.map((x) => ({ ...x, Icone: icones[x.code] ?? CircleCheck })) as p (p.code)}
        <li>
          {#if visibles.includes(p.ecran)}
            <button class={["alerte-fiche", p.code]} onclick={() => ouvrir(p.ecran, fiche?.inscription)}>
              <p.Icone size={18} /><span>{p.phrase}</span><ChevronRight size={16} />
            </button>
          {:else}
            <span class={["alerte-fiche", p.code]}><p.Icone size={18} /><span>{p.phrase}</span></span>
          {/if}
        </li>
      {/each}
    </ul>
  {:else}
    <p class="tout-va"><CircleCheck size={18} /> Rien à signaler pour cet élève.</p>
  {/if}

  <div class="fiche-grille">
    <div class="fiche-colonne">
      <section class="feuille">
        <div class="feuille-tete">
          <Users size={18} /> Tuteurs
          {#if fiche.liens.length}<button class="lien tete-geste" onclick={ajouter}><Plus size={16} /> Ajouter un contact</button>{/if}
        </div>
        {#if fiche.tuteurs.length === 0}
          <p class="vide-compte doux">Aucun tuteur enregistré.</p>
        {:else}
          <ul class="tuteurs">
            {#each fiche.tuteurs as t (t.nom_affiche + t.lien)}
              <li class="tuteur">
                <Avatar nom={t.nom_affiche} />
                <span class="ev-texte">
                  <span class="ev-titre">
                    {t.nom_affiche}
                    {#if t.principal}<span class="pastille neutre"><Star size={13} /> Contact principal</span>{/if}
                  </span>
                  <span class="doux">{t.lien}{t.compte ? ` · ${t.compte}` : ""}</span>
                </span>
                {#if t.telephone}
                  <span class="telephone"><Phone size={15} /> {t.telephone}</span>
                {:else}
                  <span class="doux">Pas de téléphone</span>
                {/if}
              </li>
            {/each}
          </ul>
        {/if}
      </section>
      <section class="feuille">
        <div class="feuille-tete"><History size={18} /> Dans l'école</div>
        <ol class="parcours">
          {#each fiche.parcours as a (a.annee + a.situation)}
            <li>
              <span class="parcours-annee">{a.annee}</span>
              <span>{a.classe ?? "Sans classe"}</span>
              <span class="doux">{a.situation}</span>
              {#if a.examen}<span class="parcours-examen"><Award size={15} /> {a.examen}</span>{/if}
            </li>
          {/each}
        </ol>
      </section>
    </div>

    <div class="fiche-colonne">
      {#if ["argent.encaisser", "argent.frais_eleve", "eleves.depart"].some((e) => visibles.includes(e))}
        <section class="feuille" aria-label="Actions rapides">
          <div class="feuille-tete"><Zap size={18} /> Actions rapides</div>
          <ul class="gestes">
            {#if visibles.includes("argent.encaisser")}
              <li><button onclick={() => ouvrir("argent.encaisser", fiche?.inscription)}><span class="geste-icone"><Wallet size={18} /></span> Encaisser pour cet élève <ChevronRight size={17} /></button></li>
            {/if}
            {#if visibles.includes("argent.frais_eleve")}
              <li><button onclick={() => ouvrir("argent.frais_eleve", fiche?.inscription)}><span class="geste-icone"><Receipt size={18} /></span> Frais de l'élève <ChevronRight size={17} /></button></li>
            {/if}
            {#if visibles.includes("eleves.portail") && !fiche.situation}
              <li><button onclick={() => ouvrir("eleves.portail", fiche?.inscription)}><span class="geste-icone"><Smartphone size={18} /></span> Comptes de ses parents <ChevronRight size={17} /></button></li>
            {/if}
            {#if visibles.includes("eleves.depart")}
              <li><button onclick={() => ouvrir("eleves.depart", fiche?.inscription)}><span class="geste-icone"><DoorOpen size={18} /></span> {fiche.situation ? "Voir son départ" : "Noter son départ"} <ChevronRight size={17} /></button></li>
            {/if}
          </ul>
        </section>
      {/if}
      <section class="feuille">
        <div class="feuille-tete"><IdCard size={18} /> État civil</div>
        <dl class="etat-civil">
          <dt>Naissance</dt>
          <dd>{fiche.naissance ?? "Non renseignée"}</dd>
          <dt>Parents</dt>
          <dd>{fiche.parents ?? "Non renseignés"}</dd>
        </dl>
      </section>
    </div>
  </div>
{:else if liste}
  <header class="bandeau">
    <div>
      <h1>{liste.titre}</h1>
      <p><GraduationCap size={17} /> {liste.resume}</p>
    </div>
  </header>

  <ul class="cartes-filtre" aria-label="Filtres">
    {#each liste.cartes.map((x) => ({ ...x, Icone: iconesCartes[x.groupe] })) as c (c.groupe)}
      <li>
        <button class={["carte-filtre", c.ton, c.actif && "actif"]} aria-pressed={c.actif} onclick={() => filtrer(c.groupe)}>
          <span class="carte-filtre-tete"><c.Icone size={17} /> {c.titre}</span>
          <span class="carte-filtre-nombre">{c.nombre}</span>
          <span class="carte-filtre-detail">{c.detail ?? "\u00a0"}</span>
        </button>
      </li>
    {/each}
  </ul>

  <section class={["feuille liste-eleves", charge && "charge"]}>
    <div class="outils">
      <label class="saisie outil-recherche">
        <Search size={18} />
        <input
          id="chercher"
          bind:value={texte}
          oninput={chercher}
          placeholder="Chercher un nom ou un matricule"
          autocomplete="off"
          aria-label="Chercher un élève"
        />
      </label>
      <label class="saisie outil-classe">
        <School size={18} />
        <select bind:value={classe} onchange={() => filtrer(groupe)} aria-label="Classe">
          <option value="">Toutes les classes</option>
          {#each liste.classes as k (k.classe)}
            <option value={k.classe}>{k.libelle}</option>
          {/each}
        </select>
      </label>
      {#if liste.filtre}
        <button class="lien effacer" onclick={effacer}><FilterX size={16} /> Effacer les filtres</button>
      {/if}
    </div>

    {#if liste.vide}
      <div class="vide-liste">
        <SearchX size={34} />
        <p>{liste.vide}</p>
        {#if liste.filtre}<button class="secondaire" onclick={effacer}>Effacer les filtres</button>{/if}
      </div>
    {:else}
      <div class="tableau" role="table" aria-label="Élèves">
        <div class="rang tete" role="row">
          <span role="columnheader">Élève</span>
          <span role="columnheader">Classe</span>
          <span role="columnheader">Sexe · âge</span>
          <span role="columnheader">Contact</span>
          <span role="columnheader"><span class="cache">État</span></span>
        </div>
        {#each liste.lignes as l (l.inscription)}
          <button class="rang ligne-eleve" role="row" data-eleve={l.nom_affiche} onclick={() => choisir(l.eleve)}>
            <span class="cellule-eleve" role="cell">
              <Avatar nom={l.nom_affiche} ton={l.sexe === "F" ? "fille" : "garcon"} />
              <span class="ev-texte">
                <span class="ev-titre">{l.nom_affiche}</span>
                <span class="doux">{l.matricule ?? "Sans matricule"}</span>
              </span>
            </span>
            <span role="cell">{l.classe ?? "—"}</span>
            <span role="cell" class="doux">{l.sexe}{l.age ? ` · ${l.age}` : ""}</span>
            <span role="cell" class="contact-cellule">{#if l.contact}<Phone size={14} /> <span>{l.contact}</span>{:else}<span class="doux">—</span>{/if}</span>
            <span role="cell" class="cellule-etat">
              {#if l.etat}<span class={["pastille", l.etat.ton]}>{l.etat.texte}</span>{/if}
              <ChevronRight size={17} />
            </span>
          </button>
        {/each}
      </div>
      <footer class="pied-liste">
        <span class="doux">{liste.compte}</span>
        {#if liste.pages > 1}
          <span class="pages">
            <button class="secondaire" disabled={liste.page <= 1} onclick={() => aller(liste!.page - 1)} aria-label="Page précédente"><ChevronLeft size={17} /></button>
            <span>Page {liste.page} sur {liste.pages}</span>
            <button class="secondaire" disabled={liste.page >= liste.pages} onclick={() => aller(liste!.page + 1)} aria-label="Page suivante"><ChevronRight size={17} /></button>
          </span>
        {/if}
      </footer>
    {/if}
  </section>
{/if}
