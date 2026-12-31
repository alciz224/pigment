<script lang="ts">
  // « Comptes des parents » (B52, D-113) : qui, dans les familles, suit un élève en ligne. Une
  // liste ; un clic ouvre la fiche, avec ce que le moteur permet : relier le compte que la
  // personne a déjà, en ouvrir un et remettre son code, montrer ou cacher un enfant.
  import { onMount, tick } from "svelte";
  import { moteur, phrase, sessionFinie as finie } from "../lib/moteur";
  import type { CoteCompte, EcranComptes, EnfantDuCompte, GroupeCompte, LigneCompte, PapierCompte, RemiseCompte } from "../lib/types";
  import Refus from "../composants/Refus.svelte";
  import Fait from "../composants/Fait.svelte";
  import Fenetre from "../composants/Fenetre.svelte";
  import Onglets from "../composants/Onglets.svelte";
  import Avatar from "../composants/Avatar.svelte";
  import Smartphone from "@lucide/svelte/icons/smartphone";
  import Users from "@lucide/svelte/icons/users";
  import GraduationCap from "@lucide/svelte/icons/graduation-cap";
  import CircleCheck from "@lucide/svelte/icons/circle-check";
  import CircleDashed from "@lucide/svelte/icons/circle-dashed";
  import Hourglass from "@lucide/svelte/icons/hourglass";
  import RotateCcw from "@lucide/svelte/icons/rotate-ccw";
  import Search from "@lucide/svelte/icons/search";
  import SearchX from "@lucide/svelte/icons/search-x";
  import FilterX from "@lucide/svelte/icons/filter-x";
  import School from "@lucide/svelte/icons/school";
  import Info from "@lucide/svelte/icons/info";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import EyeOff from "@lucide/svelte/icons/eye-off";
  import BriefcaseBusiness from "@lucide/svelte/icons/briefcase-business";
  import QrCode from "@lucide/svelte/icons/qr-code";
  import KeyRound from "@lucide/svelte/icons/key-round";
  import Link from "@lucide/svelte/icons/link";
  import Unlink from "@lucide/svelte/icons/unlink";
  import Archive from "@lucide/svelte/icons/archive";
  import Printer from "@lucide/svelte/icons/printer";
  import Check from "@lucide/svelte/icons/check";
  import X from "@lucide/svelte/icons/x";
  import ChevronLeft from "@lucide/svelte/icons/chevron-left";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";

  let {
    lire,
    sessionFinie,
    ouvrir,
    visibles,
    pour,
  }: {
    lire: <T>(chemin: string, corps?: object) => Promise<T | null>;
    sessionFinie: () => void;
    ouvrir: (ecran: string, inscription?: string, eleve?: string) => void;
    visibles: string[];
    // Depuis la fiche d'un élève : ses parents seulement.
    pour?: string;
  } = $props();

  // Comment relier la personne : le compte du personnel choisi, son code, ou un compte neuf.
  type Moyen = { compte: string } | "code" | "ouvrir";

  let v = $state<EcranComptes | null>(null);
  let cote = $state<CoteCompte>("parents");
  let groupe = $state<GroupeCompte>("tous");
  let classe = $state("");
  let texte = $state("");
  // svelte-ignore state_referenced_locally
  let inscription = $state(pour ?? "");
  let page = $state(1);
  let charge = $state(false);
  let envoi = $state(false);
  let refus = $state("");
  let fiche = $state<LigneCompte | null>(null);
  let moyen = $state<Moyen | null>(null);
  let geste = $state<"code" | "detacher" | null>(null);
  let code = $state("");
  let vu = $state(false);
  let remise = $state<RemiseCompte | null>(null);
  let aImprimer = $state<RemiseCompte | null>(null);
  let lecture = 0;
  let minuterie: ReturnType<typeof setTimeout> | undefined;

  const vue = () => ({ cote, groupe, classe: classe || null, texte: texte.trim() || null, inscription: inscription || null, page, fiche: fiche?.fiche ?? null });
  const parent = $derived(fiche?.fiche.cible === "tuteur");
  const pret = $derived(vu && !!moyen && (moyen !== "code" || code.trim() !== ""));

  onMount(() => {
    relire();
    return () => clearTimeout(minuterie);
  });

  function poser(e: EcranComptes) {
    v = e;
    page = e.page;
    if (fiche) fiche = e.ouverte;
  }
  async function relire() {
    clearTimeout(minuterie);
    const n = ++lecture;
    charge = true;
    const e = await lire<EcranComptes>("/bureau/comptes_parents", { vue: vue() });
    if (n !== lecture) return;
    charge = false;
    if (e) poser(e);
  }
  function filtrer() {
    page = 1;
    refus = "";
    relire();
  }
  function chercher() {
    clearTimeout(minuterie);
    minuterie = setTimeout(filtrer, 250);
  }
  function effacer() {
    texte = classe = inscription = "";
    groupe = "tous";
    filtrer();
  }
  function aller(p: number) {
    page = p;
    relire();
  }

  function recommencer() {
    moyen = geste = null;
    code = refus = "";
    vu = false;
  }
  function montrer(l: LigneCompte) {
    recommencer();
    remise = null;
    fiche = l;
    if (v) v.fait = null;
  }
  function fermer() {
    fiche = remise = null;
    recommencer();
  }
  async function choisir(m: Moyen) {
    moyen = m;
    refus = "";
    await tick();
    if (m === "code") document.getElementById("compte-code")?.focus();
  }

  async function agir(chemin: string, corps: object) {
    if (envoi) return;
    envoi = true;
    refus = "";
    clearTimeout(minuterie);
    const n = ++lecture;
    try {
      const e = await moteur.appeler<EcranComptes>(`/bureau/comptes_parents/${chemin}`, { vue: vue(), ...corps });
      if (n !== lecture) return;
      recommencer();
      poser(e);
      remise = e.remise;
    } catch (err) {
      if (finie(err)) sessionFinie();
      else {
        refus = phrase(err);
        // Un collègue a pu agir entre-temps : la fiche montre où elle en est.
        relire();
      }
    } finally {
      envoi = false;
      if (n === lecture) charge = false;
    }
  }
  function relier(f: LigneCompte) {
    if (!pret || !moyen) return;
    if (moyen === "code") agir("relier", { demande: { fiche: f.fiche, code: code.trim(), identite_verifiee: vu } });
    else if (moyen === "ouvrir") agir("ouvrir", { fiche: f.fiche, identite_verifiee: vu });
    else agir("personnel", { tuteur: f.fiche.id, compte: moyen.compte, identite_verifiee: vu });
  }
  const basculer = (x: EnfantDuCompte) => agir("montrer", { inscription: x.inscription, tuteur: x.tuteur, visible: !x.visible });

  async function imprimer(r: RemiseCompte) {
    aImprimer = r;
    await tick();
    window.print();
  }
</script>

{#if v}
  <header class="bandeau">
    <div>
      <h1>{v.titre}</h1>
      <p><Smartphone size={17} /><span>{v.resume}</span></p>
    </div>
  </header>

  {#if v.bloque}
    <div class="vide"><Info size={34} /><p>{v.bloque}</p></div>
  {:else}
    {#if v.hors_ligne}
      <ul class="annee-obstacles envoi-renvois">
        <li>
          <TriangleAlert size={18} /><span>{v.hors_ligne.phrase}</span>
          {#if visibles.includes(v.hors_ligne.ecran)}<button class="secondaire" onclick={() => ouvrir(v!.hors_ligne!.ecran)}>{v.hors_ligne.bouton}</button>{/if}
        </li>
      </ul>
    {/if}

    <Onglets
      onglets={v.onglets}
      icones={{ parents: Users, eleves: GraduationCap }}
      titre="Parents ou élèves"
      aller={(o) => {
        cote = o;
        groupe = "tous";
        filtrer();
      }}
    />

    <ul class="cartes-filtre comptes-cartes" aria-label="Filtres">
      {#each v.cartes as c (c.groupe)}
        <li>
          <button class={["carte-filtre", c.ton, c.actif && "actif"]} aria-pressed={c.actif} onclick={() => { groupe = c.groupe; filtrer(); }}>
            <span class="carte-filtre-tete">
              {#if c.groupe === "avec_compte"}<CircleCheck size={17} />{:else if c.groupe === "sans_compte"}<CircleDashed size={17} />{:else if c.groupe === "en_attente"}<Hourglass size={17} />{:else if c.groupe === "a_recommencer"}<RotateCcw size={17} />{:else}<Users size={17} />{/if}
              {c.titre}
            </span>
            <span class="carte-filtre-nombre">{c.nombre}</span>
            <span class="carte-filtre-detail">{c.detail}</span>
          </button>
        </li>
      {/each}
    </ul>

    {#if v.fait && !fiche}<Fait texte={v.fait} de={v} />{/if}
    {#if refus && !fiche}<Refus message={refus} />{/if}

    <section class={["feuille", charge && "charge"]}>
      <div class="outils">
        <label class="saisie outil-recherche">
          <Search size={18} />
          <input id="chercher-compte" bind:value={texte} oninput={chercher} placeholder={cote === "parents" ? "Un parent, son enfant, un téléphone" : "Nom ou matricule"} autocomplete="off" aria-label="Chercher un compte" />
        </label>
        <label class="saisie outil-classe">
          <School size={18} />
          <select bind:value={classe} onchange={filtrer} aria-label="Classe">
            <option value="">Toutes les classes</option>
            {#each v.classes as k (k.classe)}<option value={k.classe}>{k.libelle}</option>{/each}
          </select>
        </label>
        {#if v.filtre}<button class="lien effacer" onclick={effacer}><FilterX size={16} /> Effacer les filtres</button>{/if}
      </div>

      {#if v.vide}
        <div class="vide-liste">
          {#if v.filtre}<SearchX size={34} />{:else}<Users size={34} />{/if}
          <p>{v.vide}</p>
          {#if v.filtre}<button class="secondaire" onclick={effacer}>Effacer les filtres</button>{/if}
        </div>
      {:else}
        <ul class="absent-lignes" aria-label="Comptes" inert={charge && !fiche}>
          {#each v.lignes as l (l.fiche.id)}
            <li>
              <button class="depart-ligne" onclick={() => montrer(l)}>
                <Avatar nom={l.nom_affiche} />
                <span class="ev-texte">
                  <strong>{l.nom_affiche}</strong>
                  <span class="doux compte-enfants">{[l.detail, l.enfants_texte].filter(Boolean).join(" · ")}</span>
                </span>
                {#if l.attention}<span class="pastille attention"><EyeOff size={13} /> Ne voit aucun enfant</span>{/if}
                <span class={["pastille", l.etat.ton]}>{l.etat.texte}</span>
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

{#if fiche}
  {#if remise}{@render lecode(remise)}{:else}{@render lafiche(fiche)}{/if}
{/if}
{#if aImprimer}{@render lepapier(aImprimer, aImprimer.papier)}{/if}

{#snippet jaivu()}
  <label class="sanction-informe compte-vu"><input type="checkbox" bind:checked={vu} /> J'ai vu la personne et vérifié qui elle est</label>
{/snippet}

{#snippet lesenfants(l: LigneCompte)}
  {#if l.enfants.length}
    <span class="etiquette incident-etiquette">{l.enfants.length > 1 ? "Ses enfants" : "Son enfant"}</span>
    <ul class="compte-acces">
      {#each l.enfants as x (x.inscription)}
        <li>
          <span class="ev-texte"><strong>{x.nom_affiche}</strong><span class="doux">{x.detail}</span></span>
          <span class="doux">{x.visible ? "Visible en ligne" : "Caché"}</span>
          {#if v?.peut_ouvrir}
            <button type="button" class="interrupteur" role="switch" aria-checked={x.visible} aria-label={`Montrer ${x.nom_affiche}`} disabled={envoi} onclick={() => basculer(x)}></button>
          {/if}
        </li>
      {/each}
    </ul>
  {/if}
{/snippet}

{#snippet lafiche(l: LigneCompte)}
  <Fenetre {fermer}>
    <form
      class="formulaire incident-form"
      onsubmit={(e) => {
        e.preventDefault();
        if (geste === "code" && vu) agir("nouveau_code", { fiche: l.fiche, identite_verifiee: vu });
        else if (l.relier) relier(l);
      }}
    >
      <header class="entete">
        <span class="pastille-icone"><Smartphone size={24} /></span>
        <div>
          <h1>{l.nom_affiche}</h1>
          <p>{l.detail}</p>
        </div>
      </header>
      <div class="corps incident-corps">
        <div class="compte-etat">
          <span class={["pastille", l.etat.ton]}>{l.etat.texte}</span>
          {#each l.savoir as s}<p>{s}</p>{/each}
        </div>
        {#if v?.fait && !geste}<p class="depart-fait" role="status"><CircleCheck size={18} /> {v.fait}</p>{/if}

        {#if geste === "detacher" && l.detacher}
          <div class="annulation"><span>{l.detacher.question}</span></div>
        {:else if geste === "code"}
          <div class="indispo-savoir absent-savoir depart-signal"><TriangleAlert size={18} /><span>L'ancien mot de passe et l'ancien code ne marcheront plus.</span></div>
          {@render jaivu()}
        {:else}
          {#if l.attention}<div class="indispo-savoir absent-savoir depart-signal"><EyeOff size={18} /><span>{l.attention}</span></div>{/if}

          {#if !l.relier}{@render lesenfants(l)}{/if}
          {#if l.relier}
            <span class="etiquette incident-etiquette" id="compte-moyen">{l.classer ? "Recommencer" : "Lui donner un compte"}</span>
            <div class="annee-modes" role="radiogroup" aria-labelledby="compte-moyen">
              {#each l.personnel as p (p.compte)}
                {const choisi = $derived(typeof moyen === "object" && moyen?.compte === p.compte)}
                <button type="button" class={["annee-mode compte-personnel", choisi && "choisie"]} role="radio" aria-checked={choisi} onclick={() => choisir({ compte: p.compte })}>
                  <strong><BriefcaseBusiness size={17} /> Son compte de l'école</strong>
                  <span>{p.nom}. {p.pourquoi}</span>
                </button>
              {/each}
              <button type="button" class={["annee-mode", moyen === "code" && "choisie"]} role="radio" aria-checked={moyen === "code"} onclick={() => choisir("code")}>
                <strong><QrCode size={17} /> {parent ? "Le parent" : "L'élève"} a déjà un compte</strong>
                <span>Il montre le code de son téléphone.</span>
              </button>
              <button type="button" class={["annee-mode", moyen === "ouvrir" && "choisie"]} role="radio" aria-checked={moyen === "ouvrir"} onclick={() => choisir("ouvrir")}>
                <strong><KeyRound size={17} /> Lui ouvrir un compte</strong>
                <span>Un code à lui remettre en main propre.</span>
              </button>
            </div>
            {#if moyen === "code"}
              <span class="depart-champ">
                <label class="etiquette" for="compte-code">Le code de son téléphone</label>
                <span class="saisie"><QrCode size={18} /><input id="compte-code" bind:value={code} oninput={() => (refus = "")} placeholder="ABCD-2345" autocomplete="off" spellcheck="false" /></span>
              </span>
            {/if}
            {#if moyen}{@render jaivu()}{/if}
          {/if}
          {#if l.relier}{@render lesenfants(l)}{/if}
        {/if}

        {#if refus}<Refus message={refus} />{/if}
        <div class="panneau-actions">
          {#if geste}
            <button type="button" class="secondaire" disabled={envoi} onclick={recommencer}><X size={16} /> Non, garder</button>
            {#if geste === "detacher" && l.detacher}
              <button type="button" class="principal danger" disabled={envoi} onclick={() => agir("detacher", { fiche: l.fiche })}><Unlink size={16} /> {l.detacher.bouton}</button>
            {:else}
              <button class="principal" disabled={envoi || !vu}><KeyRound size={16} /> Faire un nouveau code</button>
            {/if}
          {:else}
            {#if l.detacher}<button type="button" class="lien danger depart-annuler" disabled={envoi} onclick={() => { recommencer(); geste = "detacher"; }}><Unlink size={16} /> {l.detacher.bouton}</button>{/if}
            {#if l.classer}<button type="button" class="lien depart-annuler" disabled={envoi} onclick={() => agir("classer", { fiche: l.fiche })}><Archive size={16} /> Ne pas recommencer</button>{/if}
            <button type="button" class="secondaire" disabled={envoi} onclick={fermer}><X size={16} /> Fermer</button>
            {#if l.nouveau_code}<button type="button" class="principal" disabled={envoi} onclick={() => { recommencer(); geste = "code"; }}><KeyRound size={16} /> Remettre un nouveau code</button>{/if}
            {#if l.relier && moyen}
              <button class="principal" disabled={!pret || envoi}>
                {#if moyen === "ouvrir"}<KeyRound size={16} /> Ouvrir le compte{:else}<Link size={16} /> Relier ce compte{/if}
              </button>
            {/if}
          {/if}
        </div>
      </div>
    </form>
  </Fenetre>
{/snippet}

{#snippet lecode(r: RemiseCompte)}
  <Fenetre {fermer}>
    <div class="formulaire incident-form">
      <header class="entete">
        <span class="pastille-icone"><KeyRound size={24} /></span>
        <div>
          <h1>Le code de {r.nom_affiche}</h1>
          <p>{v?.fait}</p>
        </div>
      </header>
      <div class="corps incident-corps">
        <dl class="compte-remise">
          <dt>Nom de connexion</dt><dd>{r.identifiant}</dd>
          <dt>Code</dt><dd class="personnel-code">{r.code}</dd>
        </dl>
        <p class="personnel-remise-aide compte-aide"><Info size={16} /> <span>{r.phrase}</span></p>
        <div class="panneau-actions">
          <button type="button" class="secondaire" onclick={() => (remise = null)}><Check size={16} /> C'est noté</button>
          <button type="button" class="principal" onclick={() => imprimer(r)}><Printer size={16} /> Imprimer</button>
        </div>
      </div>
    </div>
  </Fenetre>
{/snippet}

{#snippet lepapier(r: RemiseCompte, p: PapierCompte)}
  <div class="impression" aria-hidden="true">
    <article class="papier papier-exeat papier-compte">
      <header class="papier-tete">
        <div><strong class="papier-ecole">{p.ecole}</strong><span>{r.nom_affiche}</span></div>
        <h2>{p.titre}</h2>
      </header>
      {#if p.pour}<p class="exeat-texte">{p.pour}</p>{/if}
      <div class="compte-papier-codes">
        {#if p.portail?.dessin}
          <svg viewBox="0 0 {p.portail.dessin.cote} {p.portail.dessin.cote}" shape-rendering="crispEdges"><path d={p.portail.dessin.trace} /></svg>
        {/if}
        <div>
          {#if p.portail}<div class="exeat-code"><span>Adresse</span><strong class="compte-adresse">{p.portail.adresse}</strong></div>{/if}
          <div class="exeat-code"><span>Nom de connexion</span><strong>{r.identifiant}</strong></div>
          <div class="exeat-code"><span>Code</span><strong>{r.code}</strong></div>
        </div>
      </div>
      <ol>{#each p.etapes as x}<li>{x}</li>{/each}</ol>
      <p>{p.garde}</p>
      <p class="papier-date">{p.remis}</p>
    </article>
  </div>
{/snippet}
