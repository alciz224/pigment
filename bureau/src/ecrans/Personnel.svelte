<script lang="ts">
  // « Personnel » (B35, D-094) : une ligne par personne — ce qu'elle fait, ce qu'elle enseigne, si
  // elle se connecte. Le moteur dit ce que chacun peut changer ; l'écran montre et renvoie.
  import { onMount, tick } from "svelte";
  import { codeRefus, moteur, phrase, sessionFinie as finie } from "../lib/moteur";
  import type { Cible, EcranPersonnel, GroupePersonnel, LignePersonne, RoleAuChoix } from "../lib/types";
  import Refus from "../composants/Refus.svelte";
  import Fait from "../composants/Fait.svelte";
  import Avatar from "../composants/Avatar.svelte";
  import Fenetre from "../composants/Fenetre.svelte";
  import Users from "@lucide/svelte/icons/users";
  import GraduationCap from "@lucide/svelte/icons/graduation-cap";
  import BriefcaseBusiness from "@lucide/svelte/icons/briefcase-business";
  import UserRound from "@lucide/svelte/icons/user-round";
  import UserPlus from "@lucide/svelte/icons/user-plus";
  import UserRoundX from "@lucide/svelte/icons/user-round-x";
  import KeyRound from "@lucide/svelte/icons/key-round";
  import LogOut from "@lucide/svelte/icons/log-out";
  import Undo2 from "@lucide/svelte/icons/undo-2";
  import Search from "@lucide/svelte/icons/search";
  import SearchX from "@lucide/svelte/icons/search-x";
  import FilterX from "@lucide/svelte/icons/filter-x";
  import ArrowRight from "@lucide/svelte/icons/arrow-right";
  import ChevronDown from "@lucide/svelte/icons/chevron-down";
  import ChevronLeft from "@lucide/svelte/icons/chevron-left";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import PenLine from "@lucide/svelte/icons/pen-line";
  import Pencil from "@lucide/svelte/icons/pencil";
  import Phone from "@lucide/svelte/icons/phone";
  import BadgeCheck from "@lucide/svelte/icons/badge-check";
  import Hash from "@lucide/svelte/icons/hash";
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
    ouvrir: (code: string) => void;
    visibles: string[];
    sessionFinie: () => void;
  } = $props();

  const icones: Record<GroupePersonnel, typeof Users> = {
    tous: Users,
    enseignants: GraduationCap,
    autres: BriefcaseBusiness,
    sans_compte: UserRound,
    a_activer: KeyRound,
    partis: UserRoundX,
  };

  type Panneau = "" | "ajouter" | "corriger" | "roles" | "compte" | "code" | "partir" | "revenir";
  let v = $state<EcranPersonnel | null>(null);
  let texte = $state("");
  let groupe = $state<GroupePersonnel>("tous");
  let page = $state(1);
  let charge = $state(false);
  let envoi = $state(false);
  let refus = $state("");
  // Le refus se lève en confirmant : même nom, ou numéro déjà connu.
  let confirmer = $state<"" | "nom" | "compte">("");
  let ouverte = $state("");
  let panneau = $state<Panneau>("");
  let lecture = 0;
  let minuterie: ReturnType<typeof setTimeout> | undefined;

  let nom = $state("");
  let prenom = $state("");
  let sexe = $state<"M" | "F" | null>(null);
  let telephone = $state("");
  let matricule = $state("");
  let identifiant = $state("");
  let avecCompte = $state(false);
  let coches = $state<string[]>([]);
  let memeNom = false;
  let memeCompte = false;

  const cle = (c: Cible) => JSON.stringify(c);
  const cleDe = (l: LignePersonne) => `${l.compte ?? ""}/${l.enseignant ?? ""}`;
  const vue = () => ({ texte: texte.trim() || null, groupe, page });
  const choisis = $derived((v?.roles ?? []).filter((r) => coches.includes(cle(r.cible))));
  // Un rôle tenu dans l'application demande un compte.
  const compteForce = $derived(choisis.some((r) => !r.sans_compte));
  // Téléphone, matricule et sexe vont sur la fiche d'enseignant : demandés seulement là.
  const enseigne = $derived(choisis.some((r) => r.sans_compte));
  const compte = $derived(!!v?.peut_comptes && (compteForce || avecCompte));

  onMount(() => relire());

  async function relire() {
    const n = ++lecture;
    charge = true;
    const e = await lire<EcranPersonnel>("/bureau/personnel", { vue: vue() });
    if (n !== lecture) return;
    charge = false;
    if (e) poser(e);
  }
  function poser(e: EcranPersonnel) {
    v = e;
    page = e.page;
  }
  function chercher() {
    clearTimeout(minuterie);
    page = 1;
    minuterie = setTimeout(relire, 250);
  }
  function filtrer(g: GroupePersonnel) {
    groupe = g;
    page = 1;
    fermer();
    ouverte = "";
    relire();
  }
  function effacer() {
    texte = "";
    filtrer("tous");
  }
  function aller(p: number) {
    page = p;
    fermer();
    ouverte = "";
    relire();
  }
  function fermer() {
    panneau = "";
    refus = "";
    confirmer = "";
    memeNom = memeCompte = false;
  }
  function deplier(l: LignePersonne) {
    const c = cleDe(l);
    fermer();
    ouverte = ouverte === c ? "" : c;
  }
  async function montrer(p: Panneau, l?: LignePersonne) {
    fermer();
    panneau = p;
    nom = l?.nom ?? "";
    prenom = l?.prenom ?? "";
    sexe = l?.sexe ?? null;
    telephone = l?.telephone ?? "";
    matricule = l?.matricule ?? "";
    identifiant = p === "compte" ? telephone : (l?.identifiant ?? "");
    avecCompte = false;
    coches = l?.roles.map(cle) ?? [];
    if (p === "ajouter" && v?.roles.length === 1) coches = [cle(v.roles[0].cible)];
    await tick();
    document.querySelector(".annee-panneau")?.scrollIntoView({ block: "nearest" });
  }
  function basculer(r: RoleAuChoix) {
    const c = cle(r.cible);
    coches = coches.includes(c) ? coches.filter((x) => x !== c) : [...coches, c];
  }

  async function agir(chemin: string, corps: object) {
    lecture++;
    envoi = true;
    refus = "";
    confirmer = "";
    try {
      const e = await moteur.appeler<EcranPersonnel>(`/bureau/personnel/${chemin}`, { vue: vue(), ...corps });
      fermer();
      ouverte = "";
      poser(e);
      window.scrollTo({ top: 0 });
    } catch (err) {
      if (finie(err)) return sessionFinie();
      refus = phrase(err);
      const c = codeRefus(err);
      if (c === "PERSONNE_MEME_NOM") confirmer = "nom";
      else if (c === "COMPTE_DEJA_CONNU") confirmer = "compte";
      // Ce qui a changé entre-temps se montre sous le refus ; la saisie reste.
      else relire();
    } finally {
      envoi = false;
      charge = false;
    }
  }
  const ajouter = () =>
    agir("ajouter", {
      personne: {
        nom,
        prenom,
        sexe: enseigne ? sexe : null,
        telephone: (enseigne && telephone) || null,
        matricule: (enseigne && matricule) || null,
        roles: choisis.map((r) => r.cible),
        compte,
        identifiant: identifiant || null,
        meme_nom: memeNom,
        meme_compte: memeCompte,
      },
    });
  const ouvrirCompte = (l: LignePersonne) => agir("ouvrir_compte", { enseignant: l.enseignant, identifiant, meme_compte: memeCompte });
  const corriger = (l: LignePersonne) =>
    agir("corriger", {
      qui: qui(l),
      demande: {
        nom,
        prenom,
        sexe,
        telephone: telephone || null,
        matricule: matricule || null,
        identifiant: identifiant || null,
        version_fiche: l.version_fiche,
        version_compte: l.version_compte,
      },
    });
  const changerRoles = (l: LignePersonne) => {
    const avant = l.roles.map(cle);
    agir("roles", {
      compte: l.compte,
      avant: l.roles,
      ajouter: choisis.map((r) => r.cible).filter((c) => !avant.includes(cle(c))),
      retirer: l.roles.filter((c) => !coches.includes(cle(c))),
    });
  };
  const qui = (l: LignePersonne) => ({ compte: l.compte, enseignant: l.enseignant });
  // Une autre saisie : ce qui avait été confirmé ne l'est plus.
  function saisir() {
    confirmer = "";
    memeNom = memeCompte = false;
  }
  function oui(envoyer: () => void) {
    if (confirmer === "nom") memeNom = true;
    else memeCompte = true;
    envoyer();
  }
</script>

{#snippet boutons(texteBouton: string, envoyer: () => void, bloque = false)}
  {#if refus}<Refus message={refus} />{/if}
  <div class="panneau-actions">
    <button type="button" class="secondaire" disabled={envoi} onclick={fermer}><X size={16} /> Annuler</button>
    {#if confirmer}
      <button type="button" class="principal" disabled={envoi} onclick={() => oui(envoyer)}><Check size={18} /> {confirmer === "nom" ? "C'est une autre personne" : "Oui, la même personne"}</button>
    {:else}
      <button class="principal" disabled={envoi || bloque}><Check size={18} /> {envoi ? "…" : texteBouton}</button>
    {/if}
  </div>
{/snippet}

{#snippet identite()}
  <div class="annee-champs">
    <span>
      <label class="etiquette" for="personne-nom">Nom</label>
      <span class="saisie"><PenLine size={18} /><input id="personne-nom" bind:value={nom} oninput={saisir} autocomplete="off" /></span>
    </span>
    <span>
      <label class="etiquette" for="personne-prenom">Prénom</label>
      <span class="saisie"><PenLine size={18} /><input id="personne-prenom" bind:value={prenom} oninput={saisir} autocomplete="off" /></span>
    </span>
  </div>
{/snippet}

{#snippet fiche()}
  <div class="annee-champs">
    <span>
      <label class="etiquette" for="personne-telephone">Téléphone <span class="doux">(facultatif)</span></label>
      <span class="saisie"><Phone size={18} /><input id="personne-telephone" inputmode="tel" bind:value={telephone} oninput={saisir} placeholder="622 00 00 00" autocomplete="off" /></span>
    </span>
    <span>
      <label class="etiquette" for="personne-matricule">Matricule <span class="doux">(facultatif)</span></label>
      <span class="saisie"><Hash size={18} /><input id="personne-matricule" bind:value={matricule} autocomplete="off" /></span>
    </span>
    <span>
      <span class="etiquette" id="personne-sexe">Sexe <span class="doux">(facultatif)</span></span>
      <span class="annee-jours segments" role="group" aria-labelledby="personne-sexe">
        {#each [["F", "Femme"], ["M", "Homme"]] as const as [s, l] (s)}
          <button type="button" class={["secondaire", sexe === s && "choisie"]} aria-pressed={sexe === s} onclick={() => (sexe = sexe === s ? null : s)}>{l}</button>
        {/each}
      </span>
    </span>
  </div>
{/snippet}

{#snippet quiFaitQuoi()}
  <div class="personnel-roles" role="group" aria-label="Que fait cette personne ?">
    {#each v?.roles ?? [] as r (cle(r.cible))}
      {const oui = $derived(coches.includes(cle(r.cible)))}
      <button type="button" class={["personnel-role", oui && "choisie"]} aria-pressed={oui} onclick={() => basculer(r)}>
        <span class="personnel-coche">{#if oui}<Check size={15} />{/if}</span>
        <span><strong>{r.libelle}</strong><span class="doux">{r.detail}</span></span>
      </button>
    {/each}
  </div>
{/snippet}

{#snippet connexion()}
  <span>
    <label class="etiquette" for="personne-identifiant">Se connecte avec</label>
    <span class="saisie"><KeyRound size={18} /><input id="personne-identifiant" bind:value={identifiant} oninput={saisir} placeholder={(enseigne && telephone) || "Son téléphone, ou un nom de connexion"} autocomplete="off" /></span>
  </span>
{/snippet}

{#if v}
  <header class="bandeau">
    <div>
      <h1>{v.titre}</h1>
      <p><Users size={17} /><span>{v.resume}</span></p>
    </div>
    <div class="bandeau-actions">
      {#if v.roles.length}<button class="principal bandeau-bouton" disabled={envoi} onclick={() => { ouverte = ""; montrer("ajouter"); }}><UserPlus size={18} /> Ajouter une personne</button>{/if}
    </div>
  </header>

  {#if v.remise}
    <section class="personnel-remise" aria-label="Code à remettre">
      <span class="pastille-icone"><KeyRound size={24} /></span>
      <div>
        <span>À remettre à <strong>{v.remise.nom_affiche}</strong></span>
        <output class="personnel-code">{v.remise.code}</output>
        <span>Se connecte avec : <strong>{v.remise.identifiant}</strong></span>
        <span class="personnel-remise-aide">{v.remise.phrase}</span>
      </div>
      <button type="button" class="secondaire" onclick={() => { if (v) v.remise = null; }}><Check size={17} /> C'est noté</button>
    </section>
  {/if}
  {#if v.fait}
    <Fait texte={v.fait} de={v}>
      {#if v.ensuite && visibles.includes(v.ensuite.ecran)}
        <span class="jours-ensuite">{v.ensuite.phrase} <button type="button" class="lien jours-lien" onclick={() => ouvrir(v!.ensuite!.ecran)}>{v.ensuite.bouton} <ArrowRight size={16} /></button></span>
      {/if}
    </Fait>
  {/if}

  {#if panneau === "ajouter"}
    <Fenetre fermer={fermer}>
      <form class="formulaire cloture-confirmer annee-panneau prog-feuille" onsubmit={(ev) => { ev.preventDefault(); ajouter(); }}>
        <header class="entete">
          <span class="pastille-icone"><UserPlus size={24} /></span>
          <div><h1>Ajouter une personne</h1><p>Son nom et son rôle suffisent.</p></div>
        </header>
        <div class="corps">
          {@render identite()}
          {#if v.roles.length > 1}
            <span class="etiquette">Que fait cette personne ?</span>
            {@render quiFaitQuoi()}
          {/if}
          {#if enseigne}{@render fiche()}{/if}
          {#if v.peut_comptes && choisis.length}
            <label class="jours-coche"><input type="checkbox" checked={compte} disabled={compteForce} onchange={(ev) => (avecCompte = ev.currentTarget.checked)} /><span>Se connecte à l'application</span></label>
            {#if compte}{@render connexion()}{/if}
          {/if}
          {@render boutons("Ajouter", ajouter, !nom.trim() || !prenom.trim() || !choisis.length || (compte && !identifiant.trim() && !(enseigne && telephone.trim())))}
        </div>
      </form>
    </Fenetre>
  {/if}

  <ul class="cartes-filtre cartes-impayes personnel-cartes" aria-label="Filtres">
    {#each v.cartes as c (c.groupe)}
      {const Icone = $derived(icones[c.groupe])}
      <li>
        <button class={["carte-filtre", c.ton, c.actif && "actif"]} aria-pressed={c.actif} onclick={() => filtrer(c.groupe)}>
          <span class="carte-filtre-tete"><Icone size={17} /> {c.titre}</span>
          <span class="carte-filtre-nombre">{c.nombre}</span>
          <span class="carte-filtre-detail">{c.detail}</span>
        </button>
      </li>
    {/each}
  </ul>

  <section class={["feuille", charge && "charge"]}>
    <div class="outils">
      <label class="saisie outil-recherche">
        <Search size={18} />
        <input id="chercher-personne" bind:value={texte} oninput={chercher} placeholder="Chercher un nom ou un téléphone" autocomplete="off" aria-label="Chercher une personne" />
      </label>
      {#if v.filtre}<button class="lien effacer" onclick={effacer}><FilterX size={16} /> Effacer les filtres</button>{/if}
    </div>
    {#if v.vide}
      <div class="vide-liste">
        {#if v.filtre}<SearchX size={34} />{:else}<Users size={34} />{/if}
        <p>{v.vide}</p>
      </div>
    {:else}
      <ul class="classes-liste personnel-liste" aria-label="Personnel">
        {#each v.lignes as l (cleDe(l))}
          {const depliee = $derived(ouverte === cleDe(l))}
          <li class="personnel-ligne">
            <button type="button" class="personnel-tete" aria-expanded={depliee} onclick={() => deplier(l)}>
              <Avatar nom={l.nom_affiche} ton={l.sexe === "F" ? "fille" : ""} />
              <span class="personnel-texte">
                <strong>{l.nom_affiche}</strong>
                <span>{l.fait_quoi}</span>
                {#if l.cours}<span class="doux">{l.cours}</span>{/if}
              </span>
              {#if l.etat}<span class={["pastille", l.etat.ton]}>{l.etat.texte}</span>{/if}
              <span class={["personnel-chevron", depliee && "ouvert"]}><ChevronDown size={18} /></span>
            </button>
            {#if depliee}
              <div class="personnel-detail">
                {#if l.telephone || l.matricule || l.identifiant}
                  <p class="doux personnel-faits">
                    {#if l.telephone}<span><Phone size={15} /> {l.telephone}</span>{/if}
                    {#if l.identifiant}<span><KeyRound size={15} /> Se connecte avec {l.identifiant}</span>{/if}
                    {#if l.matricule}<span><Hash size={15} /> {l.matricule}</span>{/if}
                  </p>
                {/if}
                {#if l.bloque}<p class="info"><Info size={18} /><span>{l.bloque}</span></p>{/if}
                {#if !panneau || panneau === "ajouter"}
                  <div class="impaye-actions">
                    {#if l.peut.roles && !l.parti}<button class="secondaire" onclick={() => montrer("roles", l)}><BadgeCheck size={17} /> Changer ses rôles</button>{/if}
                    {#if l.peut.ouvrir_compte}<button class="secondaire" onclick={() => montrer("compte", l)}><KeyRound size={17} /> Lui ouvrir un compte</button>{/if}
                    {#if l.peut.code}<button class="secondaire" onclick={() => montrer("code", l)}><KeyRound size={17} /> Nouveau code</button>{/if}
                    {#if l.peut.corriger}<button class="secondaire" onclick={() => montrer("corriger", l)}><Pencil size={17} /> Corriger</button>{/if}
                    {#if l.peut.revenir}<button class="secondaire" onclick={() => montrer("revenir", l)}><Undo2 size={17} /> Noter son retour</button>{:else if l.parti && l.peut.roles}<button class="secondaire" onclick={() => montrer("roles", l)}><Undo2 size={17} /> Lui redonner un rôle</button>{/if}
                    {#if l.peut.partir}<button class="lien" onclick={() => montrer("partir", l)}><LogOut size={16} /> Noter son départ</button>{/if}
                  </div>
                {:else if panneau === "roles"}
                  <form class="annee-retirer annee-panneau" onsubmit={(ev) => { ev.preventDefault(); changerRoles(l); }}>
                    {@render quiFaitQuoi()}
                    {@render boutons("Enregistrer", () => changerRoles(l), l.roles.length === coches.length && l.roles.every((r) => coches.includes(cle(r))))}
                  </form>
                {:else if panneau === "corriger"}
                  <form class="annee-retirer annee-panneau" onsubmit={(ev) => { ev.preventDefault(); corriger(l); }}>
                    {@render identite()}
                    {#if l.enseignant}{@render fiche()}{/if}
                    {#if l.identifiant}{@render connexion()}{/if}
                    {@render boutons("Enregistrer", () => corriger(l), !nom.trim() || !prenom.trim())}
                  </form>
                {:else if panneau === "compte"}
                  <form class="annee-retirer annee-panneau" onsubmit={(ev) => { ev.preventDefault(); ouvrirCompte(l); }}>
                    <p>Pour voir ses classes, faire l'appel et saisir ses notes.</p>
                    {@render connexion()}
                    {@render boutons("Ouvrir son compte", () => ouvrirCompte(l), !identifiant.trim())}
                  </form>
                {:else if panneau === "code"}
                  <form class="annee-retirer annee-panneau" onsubmit={(ev) => { ev.preventDefault(); agir("code", { compte: l.compte }); }}>
                    <p>Son mot de passe actuel ne marchera plus, et ses sessions ouvertes se fermeront. Un code à lui remettre s'affichera.</p>
                    {@render boutons("Faire un nouveau code", () => {})}
                  </form>
                {:else if panneau === "partir"}
                  <form class="annee-retirer annee-panneau" onsubmit={(ev) => { ev.preventDefault(); agir("partir", { qui: qui(l) }); }}>
                    <p>Cette personne n'entrera plus dans l'application de l'école. Tout ce qu'elle a fait reste, et son retour restera possible.</p>
                    {#if l.a_confier}<p class="annee-alerte"><Info size={18} /> <span>{l.a_confier}</span></p>{/if}
                    {@render boutons("Noter son départ", () => {})}
                  </form>
                {:else if panneau === "revenir"}
                  <form class="annee-retirer annee-panneau" onsubmit={(ev) => { ev.preventDefault(); agir("revenir", { qui: qui(l) }); }}>
                    <p>Cette personne retrouve sa fiche{l.compte ? " et son compte" : ""}, comme avant.</p>
                    {@render boutons("Noter son retour", () => {})}
                  </form>
                {/if}
              </div>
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
{:else}
  <p class="doux">Un instant…</p>
{/if}
