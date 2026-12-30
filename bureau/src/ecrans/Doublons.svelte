<script lang="ts">
  // « Fiches en double » (B51, D-112) : les fiches qui se ressemblent, les deux côte à côte, et ce
  // qui va se passer avant de réunir. Le moteur compare, propose et rédige ; une personne décide.
  import { onMount, tick } from "svelte";
  import { moteur, phrase, sessionFinie as finie } from "../lib/moteur";
  import type { ChampCompare, EcranDoublons, EleveATrouver, FenetreDoublon, GroupeDoublon, LigneDoublon } from "../lib/types";
  import Refus from "../composants/Refus.svelte";
  import Fait from "../composants/Fait.svelte";
  import Fenetre from "../composants/Fenetre.svelte";
  import Copy from "@lucide/svelte/icons/copy";
  import CopyCheck from "@lucide/svelte/icons/copy-check";
  import Users from "@lucide/svelte/icons/users";
  import UserRound from "@lucide/svelte/icons/user-round";
  import School from "@lucide/svelte/icons/school";
  import Search from "@lucide/svelte/icons/search";
  import SearchX from "@lucide/svelte/icons/search-x";
  import FilterX from "@lucide/svelte/icons/filter-x";
  import Fingerprint from "@lucide/svelte/icons/fingerprint";
  import History from "@lucide/svelte/icons/history";
  import Info from "@lucide/svelte/icons/info";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import CircleMinus from "@lucide/svelte/icons/circle-minus";
  import Check from "@lucide/svelte/icons/check";
  import Merge from "@lucide/svelte/icons/merge";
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

  let v = $state<EcranDoublons | null>(null);
  let groupe = $state<GroupeDoublon | null>(null);
  let texte = $state("");
  let classe = $state("");
  let page = $state(1);
  let charge = $state(false);
  let refus = $state("");
  let envoi = $state(false);
  let fait = $state<{ texte: string; a_faire: string[] } | null>(null);

  // Comparer deux fiches qu'on choisit soi-même.
  let choisit = $state(false);
  let recherche = $state("");
  let trouves = $state<EleveATrouver[]>([]);
  let cherche = $state(false);
  let premier = $state<EleveATrouver | null>(null);

  let paire = $state<FenetreDoublon | null>(null);
  // Le côté retenu pour chaque élément où les deux fiches ne disent pas la même chose.
  let retenus = $state<Record<string, 0 | 1>>({});
  let confirme = $state(false);

  let lecture = 0;
  // Une réponse qui arrive après la fermeture ne rouvre rien.
  let fenetre = 0;
  let minuterie: ReturnType<typeof setTimeout> | undefined;
  let quete = 0;

  const vue = () => ({ groupe, texte: texte.trim() || null, classe: classe || null, page });

  onMount(relire);

  function poser(e: EcranDoublons) {
    v = e;
    page = e.page;
    groupe = e.cartes.find((c) => c.actif)?.groupe ?? null;
    if (e.fait) fait = { texte: e.fait, a_faire: e.a_faire };
  }
  async function relire() {
    const n = ++lecture;
    charge = true;
    const e = await lire<EcranDoublons>("/bureau/doublons", { vue: vue() });
    if (n !== lecture) return;
    charge = false;
    if (e) poser(e);
  }
  function filtrer(g: GroupeDoublon) {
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
  async function ecrire(chemin: string, corps: object) {
    lecture++;
    clearTimeout(minuterie);
    charge = false;
    const e = await essayer<EcranDoublons>(chemin, { vue: vue(), ...corps });
    if (!e) return;
    fermer();
    poser(e);
  }

  function fermer() {
    fenetre++;
    quete++;
    choisit = confirme = cherche = false;
    premier = null;
    paire = null;
    trouves = [];
    recherche = "";
    refus = "";
  }

  async function comparer(eleves: [string, string]) {
    fait = null;
    const ici = fenetre;
    const f = await essayer<FenetreDoublon>("/bureau/doublons/comparer", { eleves });
    if (!f || ici !== fenetre) return;
    choisit = false;
    retenus = Object.fromEntries(f.champs.filter((c) => c.etat === "a_choisir").map((c) => [c.code, 0]));
    paire = f;
  }
  function voir(l: LigneDoublon) {
    if (l.fiche) ouvrir("eleves.fiche", undefined, l.eleves[0]);
    else comparer(l.eleves);
  }

  async function commencer() {
    fermer();
    fait = null;
    choisit = true;
    await tick();
    document.querySelector<HTMLElement>("#doublon-recherche")?.focus();
  }
  function chercherEleve() {
    clearTimeout(minuterie);
    const n = ++quete;
    const t = recherche.trim();
    if (t.length < 2) {
      trouves = [];
      cherche = false;
      return;
    }
    minuterie = setTimeout(async () => {
      const l = (await lire<EleveATrouver[]>("/bureau/trouver_eleves", { texte: t })) ?? [];
      if (n !== quete) return;
      trouves = l.filter((e) => e.eleve !== premier?.eleve).slice(0, 8);
      cherche = true;
    }, 250);
  }
  async function prendre(e: EleveATrouver) {
    if (premier) return comparer([premier.eleve, e.eleve]);
    premier = e;
    quete++;
    recherche = "";
    trouves = [];
    cherche = false;
    await tick();
    document.querySelector<HTMLElement>("#doublon-recherche")?.focus();
  }

  function reunir(f: FenetreDoublon) {
    // Le moteur garde la première fiche ; seul ce qu'on prend à l'autre s'envoie.
    const choix = Object.fromEntries(f.champs.filter((c) => retenus[c.code] === 1).map((c) => [c.code, c.brutes[1]]));
    ecrire("/bureau/doublons/reunir", { demande: { eleves: f.eleves, choix, malgre_ecart: !!f.deja_ecarte } });
  }
</script>

{#if v}
  <header class="bandeau">
    <div>
      <h1>{v.titre}</h1>
      <p><Copy size={17} /><span>{v.resume}</span></p>
    </div>
    <button class="principal bandeau-bouton" onclick={commencer}><Search size={18} /> Comparer deux fiches</button>
  </header>

  {#if choisit}{@render deuxFiches()}{:else if paire}{@render memeEnfant(paire)}{/if}

  <ul class="cartes-filtre cartes-suivi" aria-label="Filtres">
    {#each v.cartes as c (c.groupe)}
      <li>
        <button class={["carte-filtre", c.ton, c.actif && "actif"]} aria-pressed={c.actif} onclick={() => filtrer(c.groupe)}>
          <span class="carte-filtre-tete">
            {#if c.groupe === "reunies"}<CopyCheck size={17} />{:else if c.groupe === "differents"}<Users size={17} />{:else}<Copy size={17} />{/if}
            {c.titre}
          </span>
          <span class="carte-filtre-nombre">{c.nombre}</span>
          <span class="carte-filtre-detail">{c.detail}</span>
        </button>
      </li>
    {/each}
  </ul>

  {#if fait}
    <Fait texte={fait.texte} de={fait} />
    {#each fait.a_faire as t, i (i)}
      <div class="indispo-savoir absent-savoir depart-signal"><TriangleAlert size={18} /><span>{t}</span></div>
    {/each}
  {/if}
  {#if refus && !choisit && !paire}<Refus message={refus} />{/if}

  <section class={["feuille liste-suivi", charge && "charge"]}>
    <div class="outils">
      <label class="saisie outil-recherche">
        <Search size={18} />
        <input bind:value={texte} oninput={chercher} placeholder="Nom ou matricule, même ancien" autocomplete="off" aria-label="Chercher" />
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
        {#if v.filtre}<SearchX size={34} />{:else}<CopyCheck size={34} />{/if}
        <p>{v.vide}</p>
        {#if v.filtre}<button class="secondaire" onclick={effacer}>Effacer les filtres</button>{/if}
      </div>
    {:else}
      <ul class="absent-lignes" aria-label="Paires de fiches">
        {#each v.lignes as l (l.eleves.join())}
          <li>
            <button class="depart-ligne" disabled={envoi || (!!l.fiche && !visibles.includes("eleves.fiche"))} onclick={() => voir(l)}>
              <span class="ev-texte">
                <strong>{l.nom_affiche}</strong>
                <span class="doublon-fiches">{#each l.fiches as f, i (i)}<span>{f}</span>{/each}</span>
                <span class="absent-quand">{#if l.fiche || l.ton === "neutre"}<History size={15} />{:else}<Fingerprint size={15} />{/if} {l.raison}</span>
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

{#snippet deuxFiches()}
  <Fenetre {fermer}>
    <form class="formulaire incident-form" onsubmit={(e) => e.preventDefault()}>
      <header class="entete">
        <span class="pastille-icone"><Search size={24} /></span>
        <div>
          <h1>Comparer deux fiches</h1>
          <p>Un nom écrit de deux façons, par exemple.</p>
        </div>
      </header>
      <div class="corps incident-corps">
        {#if premier}
          <div class="ecrire-eleve">
            <span>{premier.nom_affiche} <span class="doux">{[premier.detail, premier.matricule].filter(Boolean).join(" · ")}</span></span>
            <button type="button" class="lien" disabled={envoi} onclick={commencer}>Changer</button>
          </div>
        {/if}
        <label class="etiquette incident-etiquette" for="doublon-recherche">{premier ? "La deuxième fiche" : "La première fiche"}</label>
        <div class="ecrire-recherche depart-recherche">
          <span class="saisie">
            <Search size={18} />
            <input id="doublon-recherche" bind:value={recherche} oninput={chercherEleve} placeholder="Nom ou matricule" autocomplete="off" />
          </span>
          {#if trouves.length}
            <ul class="ecrire-trouves">
              {#each trouves as t (t.eleve)}
                <li><button type="button" disabled={envoi} onclick={() => prendre(t)}>{t.nom_affiche} <span class="doux">{[t.detail, t.matricule].filter(Boolean).join(" · ")}</span></button></li>
              {/each}
            </ul>
          {:else if cherche}
            <span class="doux">Aucun{premier ? " autre" : ""} élève ne porte ce nom.</span>
          {/if}
        </div>
        {#if refus}<Refus message={refus} />{/if}
        <div class="panneau-actions">
          <button type="button" class="secondaire" disabled={envoi} onclick={fermer}><X size={16} /> Fermer</button>
        </div>
      </div>
    </form>
  </Fenetre>
{/snippet}

{#snippet valeur(c: ChampCompare, i: 0 | 1)}
  {#if c.etat === "a_choisir"}
    <label class={["doublon-choix", retenus[c.code] === i && "choisi"]}>
      <input type="radio" name={`doublon-${c.code}`} checked={retenus[c.code] === i} disabled={envoi} onchange={() => (retenus[c.code] = i)} />
      <span>{c.valeurs[i]}</span>
    </label>
  {:else if c.valeurs[i]}{c.valeurs[i]}{:else}<span class="doux">non rempli</span>{/if}
{/snippet}

{#snippet memeEnfant(f: FenetreDoublon)}
  <Fenetre {fermer}>
    <form class="formulaire incident-form" onsubmit={(e) => { e.preventDefault(); if (confirme && !envoi && !f.refus) reunir(f); }}>
      <header class="entete">
        <span class="pastille-icone"><Copy size={24} /></span>
        <div>
          <h1>{f.titre}</h1>
          <p>{f.phrase}</p>
        </div>
      </header>
      <div class="corps incident-corps">
        {#if f.deja_ecarte}
          <div class="indispo-savoir absent-savoir depart-signal"><History size={18} /><span>{f.deja_ecarte}</span></div>
        {/if}

        {#if !confirme}
          <table class="doublon-table">
            <thead>
              <tr>
                <td></td>
                {#each f.fiches as x, i (i)}
                  <th scope="col">
                    <strong>{x.matricule ?? x.nom_affiche}</strong>
                    <span class="doux">{x.creee}</span>
                    {#if i === 0 && !f.refus}<span class="pastille bon">Fiche gardée</span>{/if}
                  </th>
                {/each}
              </tr>
            </thead>
            <tbody>
              {#each f.champs as c (c.code)}
                <tr class={c.etat}>
                  <th scope="row">{c.libelle}</th>
                  <td>{@render valeur(c, 0)}</td>
                  <td>{@render valeur(c, 1)}</td>
                </tr>
              {/each}
              <tr>
                <th scope="row">Dans l'école</th>
                {#each f.fiches as x, i (i)}<td>{#each x.parcours as p, k (k)}<span class="doublon-ligne">{p}</span>{/each}</td>{/each}
              </tr>
              <tr>
                <th scope="row">Contacts</th>
                {#each f.fiches as x, i (i)}
                  <td>{#each x.contacts as p, k (k)}<span class="doublon-ligne">{p.qui}{#if p.telephone}<span class="doublon-numero">{p.telephone}</span>{/if}</span>{:else}<span class="doux">aucun</span>{/each}</td>
                {/each}
              </tr>
            </tbody>
          </table>
        {/if}

        {#if f.refus}
          <div class="indispo-savoir absent-savoir depart-signal"><Info size={18} /><span>{f.refus}</span></div>
        {:else}
          <h2 class="arrivee-titre">Si vous les réunissez</h2>
          <ul class="doublon-suite">
            {#each f.suite as s, i (i)}
              <li class={s.ton}>
                {#if s.ton === "perdu"}<CircleMinus size={18} />{:else if s.ton === "attention"}<TriangleAlert size={18} />{:else}<Check size={18} />{/if}
                <span>{s.texte}</span>
              </li>
            {/each}
          </ul>
          {#if confirme}<div class="annulation"><span>{f.definitif}</span></div>{/if}
        {/if}

        {#if refus}<Refus message={refus} />{/if}
        <div class="panneau-actions">
          {#if confirme}
            <button type="button" class="secondaire" disabled={envoi} onclick={() => { confirme = false; refus = ""; }}><ChevronLeft size={16} /> Revenir aux fiches</button>
            <button class="principal" disabled={envoi}>{#if envoi}…{:else}<Merge size={16} /> Réunir les deux fiches{/if}</button>
          {:else}
            {#if f.a_trancher}
              <button type="button" class="secondaire" disabled={envoi} onclick={() => ecrire("/bureau/doublons/separer", { eleves: f.eleves })}><Users size={16} /> Ce sont deux enfants</button>
            {:else}
              <button type="button" class="secondaire" disabled={envoi} onclick={fermer}><X size={16} /> Fermer</button>
            {/if}
            {#if !f.refus}
              <button type="button" class="principal" disabled={envoi} onclick={() => { confirme = true; refus = ""; }}><UserRound size={16} /> C'est le même enfant</button>
            {/if}
          {/if}
        </div>
      </div>
    </form>
  </Fenetre>
{/snippet}
