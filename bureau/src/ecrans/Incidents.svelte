<script lang="ts">
  // « Incidents » (B15, D-073) : le registre de l'année (D114), qui était là (auteurs,
  // victimes, témoins), signaler, compléter, classer (traité, sans suite), écrire au tuteur
  // sans les faits ni les autres élèves (D120). Les alertes de seuil sont une lecture, jamais
  // une sanction (D-043). Le moteur rédige tout ; l'écran ne calcule rien.
  import { onMount, tick } from "svelte";
  import Alertes from "../composants/Alertes.svelte";
  import { moteur, phrase, sessionFinie as finie } from "../lib/moteur";
  import type {
    EcranIncidents,
    EleveTrouveIncident,
    GroupeIncident,
    ImpliqueLigne,
    LigneIncident,
    RoleImplication,
    StatutIncident,
  } from "../lib/types";
  import Refus from "../composants/Refus.svelte";
  import Fait from "../composants/Fait.svelte";
  import Fenetre from "../composants/Fenetre.svelte";
  import ShieldAlert from "@lucide/svelte/icons/shield-exclamation-point";
  import CheckCheck from "@lucide/svelte/icons/check-check";
  import ArchiveX from "@lucide/svelte/icons/archive-x";
  import ListChecks from "@lucide/svelte/icons/list-checks";
  import Search from "@lucide/svelte/icons/search";
  import School from "@lucide/svelte/icons/school";
  import FilterX from "@lucide/svelte/icons/filter-x";
  import SearchX from "@lucide/svelte/icons/search-x";
  import CircleCheck from "@lucide/svelte/icons/circle-check";
  import Info from "@lucide/svelte/icons/info";
  import CalendarDays from "@lucide/svelte/icons/calendar-days";
  import Clock from "@lucide/svelte/icons/clock";
  import MapPin from "@lucide/svelte/icons/map-pin";
  import Flag from "@lucide/svelte/icons/flag";
  import TextQuote from "@lucide/svelte/icons/text-quote";
  import Users from "@lucide/svelte/icons/users";
  import UserPlus from "@lucide/svelte/icons/user-plus";
  import UserX from "@lucide/svelte/icons/user-x";
  import MessageSquare from "@lucide/svelte/icons/message-square";
  import IdCard from "@lucide/svelte/icons/id-card";
  import Plus from "@lucide/svelte/icons/plus";
  import ChevronLeft from "@lucide/svelte/icons/chevron-left";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import Send from "@lucide/svelte/icons/send";
  import X from "@lucide/svelte/icons/x";

  let {
    lire,
    sessionFinie,
    ouvrir,
    visibles,
  }: {
    lire: <T>(chemin: string, corps?: object) => Promise<T | null>;
    sessionFinie: () => void;
    ouvrir: (ecran: string, inscription?: string, eleve?: string) => void;
    visibles: string[];
  } = $props();

  type Choisi = { inscription: string; libelle: string; role: RoleImplication };
  let v = $state<EcranIncidents | null>(null);
  let texte = $state("");
  let groupe = $state<GroupeIncident>("a_traiter");
  let classe = $state("");
  let page = $state(1);
  let charge = $state(false);
  let refus = $state("");
  let envoi = $state(false);
  // Le formulaire « Signaler » ; un panneau sous une ligne (ajouter un élève, écrire).
  let signalement = $state(false);
  let panneau = $state<{ incident: string; quoi: "ajouter" | "ecrire"; inscription?: string } | null>(null);
  let typeFaute = $state("");
  let date = $state("");
  let heure = $state("");
  let lieu = $state("");
  let description = $state("");
  let choisis = $state<Choisi[]>([]);
  let role = $state<RoleImplication>("auteur");
  let recherche = $state("");
  let trouves = $state<EleveTrouveIncident[]>([]);
  let contenu = $state("");
  let lecture = 0;
  let minuterie: ReturnType<typeof setTimeout> | undefined;
  let minuterieEleve: ReturnType<typeof setTimeout> | undefined;

  const vue = () => ({ groupe, classe: classe || null, texte: texte.trim() || null, page });
  const pret = $derived(typeFaute !== "" && date !== "" && description.trim() !== "");

  onMount(relire);

  async function relire() {
    const n = ++lecture;
    charge = true;
    const e = await lire<EcranIncidents>("/bureau/incidents", { vue: vue() });
    if (n !== lecture) return;
    charge = false;
    if (e) poser(e);
  }
  function poser(e: EcranIncidents) {
    v = e;
    page = e.page;
  }
  function chercher() {
    clearTimeout(minuterie);
    page = 1;
    minuterie = setTimeout(relire, 250);
  }
  function filtrer(g: GroupeIncident) {
    groupe = g;
    page = 1;
    panneau = null;
    relire();
  }
  function effacer() {
    texte = "";
    groupe = "a_traiter";
    classe = "";
    page = 1;
    relire();
  }
  function aller(p: number) {
    page = p;
    relire();
  }

  async function ouvrirSignalement() {
    signalement = true;
    panneau = null;
    refus = "";
    typeFaute = "";
    date = v?.aujourd_hui ?? "";
    heure = "";
    lieu = "";
    description = "";
    choisis = [];
    role = "auteur";
    recherche = "";
    trouves = [];
    await tick();
    document.querySelector<HTMLElement>("#type-incident")?.focus();
  }
  async function ouvrirPanneau(l: LigneIncident, quoi: "ajouter" | "ecrire", i?: ImpliqueLigne) {
    panneau = { incident: l.incident, quoi, inscription: i?.ecrire_a ?? undefined };
    signalement = false;
    refus = "";
    role = "auteur";
    recherche = "";
    trouves = [];
    contenu = i?.message ?? "";
    await tick();
    document.querySelector<HTMLElement>(quoi === "ecrire" ? "#message-incident" : "#eleve-incident")?.focus();
  }

  function chercherEleve() {
    clearTimeout(minuterieEleve);
    const t = recherche.trim();
    if (t.length < 2) {
      trouves = [];
      return;
    }
    minuterieEleve = setTimeout(async () => {
      trouves = (await lire<EleveTrouveIncident[]>("/bureau/incidents/chercher", { texte: t })) ?? [];
    }, 200);
  }
  function choisir(t: EleveTrouveIncident) {
    if (!choisis.some((c) => c.inscription === t.inscription)) choisis.push({ ...t, role });
    recherche = "";
    trouves = [];
    document.querySelector<HTMLElement>("#eleve-incident")?.focus();
  }

  async function agir(chemin: string, corps: object, avecVue = true) {
    envoi = true;
    refus = "";
    try {
      poser(await moteur.appeler<EcranIncidents>(chemin, avecVue ? { vue: vue(), ...corps } : corps));
      panneau = null;
    } catch (err) {
      if (finie(err)) sessionFinie();
      else refus = phrase(err);
    } finally {
      envoi = false;
    }
  }

  async function signaler() {
    envoi = true;
    refus = "";
    try {
      const e = await moteur.appeler<EcranIncidents>("/bureau/incidents/signaler", {
        demande: {
          type_faute: typeFaute,
          date,
          heure: heure ? `${heure}:00.0` : null,
          lieu: lieu.trim() || null,
          description,
          impliques: choisis.map((c) => ({ inscription: c.inscription, role: c.role, commentaire: null })),
        },
      });
      groupe = "a_traiter";
      classe = "";
      texte = "";
      poser(e);
      signalement = false;
    } catch (err) {
      if (finie(err)) sessionFinie();
      else refus = phrase(err);
    } finally {
      envoi = false;
    }
  }

  function classer(l: LigneIncident, statut: StatutIncident) {
    agir("/bureau/incidents/classer", { incident: l.incident, version: l.version, statut });
  }
</script>

{#if v}
  <header class="bandeau">
    <div>
      <h1>{v.titre}</h1>
      <p><ShieldAlert size={17} /><span>{v.resume}</span></p>
    </div>
    {#if v.peut_signaler && !v.bloque && !v.sans_type}
      <button class="principal bandeau-bouton" onclick={ouvrirSignalement}><Plus size={18} /> Signaler un incident</button>
    {/if}
  </header>

  {#if v.bloque}
    <div class="vide"><Info size={34} /><p>{v.bloque}</p></div>
  {:else}
    {#if v.sans_type}
      <div class="info-suivi incident-sans-type">
        <Info size={18} />
        <span>{v.sans_type}</span>
        {#if v.peut_adopter}
          <button class="principal" disabled={envoi} onclick={() => agir("/bureau/incidents/adopter", {}, false)}><ListChecks size={17} /> Prendre la liste proposée</button>
        {/if}
      </div>
    {/if}
    <Alertes alertes={v.alertes} suite={v.alertes_suite} />

    {#if signalement}
      {@render formulaireSignaler()}
    {/if}

    {#if v.cartes.length}
      <ul class="cartes-filtre cartes-suivi" aria-label="Filtres">
        {#each v.cartes as c, i (c.groupe)}
          <li>
            <button class={["carte-filtre", c.ton, c.actif && "actif"]} aria-pressed={c.actif} onclick={() => filtrer(c.groupe)}>
              <span class="carte-filtre-tete">
                {#if i === 0}<Flag size={17} />{:else if i === 1}<CheckCheck size={17} />{:else if i === 2}<ArchiveX size={17} />{:else}<ListChecks size={17} />{/if}
                {c.titre}
              </span>
              <span class="carte-filtre-nombre">{c.nombre}</span>
              <span class="carte-filtre-detail">{c.detail}</span>
            </button>
          </li>
        {/each}
      </ul>
    {/if}

    {#if v.fait}<Fait texte={v.fait} de={v} />{/if}
    {#if refus && !panneau && !signalement}<Refus message={refus} />{/if}

    <section class={["feuille liste-suivi", charge && "charge"]}>
      {#if v.cartes.length}
        <div class="outils">
          <label class="saisie outil-recherche">
            <Search size={18} />
            <input id="chercher-incident" bind:value={texte} oninput={chercher} placeholder="Chercher un élève ou une faute" autocomplete="off" aria-label="Chercher un incident" />
          </label>
          <label class="saisie outil-classe">
            <School size={18} />
            <select bind:value={classe} onchange={() => filtrer(groupe)} aria-label="Classe">
              <option value="">Toutes les classes</option>
              {#each v.classes as k (k.classe)}<option value={k.classe}>{k.libelle}</option>{/each}
            </select>
          </label>
          {#if v.filtre}
            <button class="lien effacer" onclick={effacer}><FilterX size={16} /> Effacer les filtres</button>
          {/if}
        </div>
      {/if}

      {#if v.vide}
        <div class="vide-liste">
          {#if v.filtre}<SearchX size={34} />{:else}<CircleCheck size={34} />{/if}
          <p>{v.vide}</p>
          {#if v.filtre}<button class="secondaire" onclick={effacer}>Effacer les filtres</button>{/if}
        </div>
      {:else}
        <ul class="suivi-lignes" aria-label="Incidents">
          {#each v.lignes as l (l.incident)}
            <li class="suivi-ligne incident-ligne" data-incident={l.titre}>
              <div class="incident-tete">
                <span class={["incident-pictogramme", l.ton_gravite]}><ShieldAlert size={20} /></span>
                <span class="ev-texte">
                  <span class="ev-titre">{l.titre}</span>
                  <span class="doux incident-quand"><CalendarDays size={13} /> {l.quand}</span>
                </span>
                <span class="incident-pastilles">
                  <span class={["pastille", l.ton_gravite]}>{l.gravite}</span>
                  <span class={["pastille", l.ton]}>{l.etat}</span>
                </span>
              </div>
              <p class="incident-description">{l.description}</p>
              <p class="doux incident-signale">{l.signale}</p>

              {#if l.sans_eleve}
                <p class="doux incident-sans-eleve"><Users size={15} /> {l.sans_eleve}</p>
              {:else}
                <ul class="incident-impliques" aria-label="Élèves">
                  {#each l.impliques as i (i.inscription)}
                    <li class="incident-implique" data-eleve={i.nom_affiche}>
                      <span class={["incident-role", i.role]}>{i.role_libelle}</span>
                      <span class="ev-texte">
                        <span class="incident-nom">{i.nom_affiche}</span>
                        <span class="doux">{i.classe}{i.sanctions.length ? ` · ${i.sanctions.join(", ")}` : ""}</span>
                      </span>
                      {#if i.ecrire_a}
                        <button class="lien" onclick={() => ouvrirPanneau(l, "ecrire", i)}><MessageSquare size={15} /> Écrire</button>
                      {/if}
                      {#if visibles.includes("eleves.fiche") || visibles.includes("eleves.trouver")}
                        <button class="lien" onclick={() => ouvrir("eleves.fiche", undefined, i.eleve)}><IdCard size={15} /> Fiche</button>
                      {/if}
                      {#if i.peut_retirer}
                        <button class="lien incident-retirer" disabled={envoi} aria-label={`Retirer ${i.nom_affiche}`} title="Retirer de l'incident" onclick={() => agir("/bureau/incidents/retirer", { incident: l.incident, inscription: i.inscription })}><UserX size={15} /></button>
                      {/if}
                    </li>
                  {/each}
                </ul>
              {/if}

              {#if l.peut_completer || l.peut_classer}
                <div class="suivi-actions">
                  {#if l.peut_classer}
                    <button class="principal" disabled={envoi} onclick={() => classer(l, "traite")}><CheckCheck size={17} /> Marquer traité</button>
                    <button class="secondaire" disabled={envoi} onclick={() => classer(l, "classe_sans_suite")}><ArchiveX size={17} /> Classer sans suite</button>
                  {/if}
                  {#if l.peut_completer}
                    <button class="secondaire" onclick={() => ouvrirPanneau(l, "ajouter")}><UserPlus size={17} /> Ajouter un élève</button>
                  {/if}
                </div>
              {/if}

              {#if panneau?.incident === l.incident}
                {@render panneauLigne(l)}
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

{#snippet roles()}
  <div class="incident-roles" role="radiogroup" aria-label="Rôle">
    {#each v!.roles as r (r.code)}
      <button type="button" role="radio" aria-checked={role === r.code} class={["ecrire-public", role === r.code && "actif"]} onclick={() => (role = r.code as RoleImplication)}>{r.libelle}</button>
    {/each}
  </div>
{/snippet}

{#snippet chercheur()}
  <div class="ecrire-recherche">
    <span class="saisie">
      <Search size={18} />
      <input id="eleve-incident" bind:value={recherche} oninput={chercherEleve} placeholder="Nom ou matricule" autocomplete="off" aria-label="Chercher un élève" />
    </span>
    {#if trouves.length}
      <ul class="ecrire-trouves">
        {#each trouves as t (t.inscription)}
          <li><button type="button" onclick={() => (panneau ? agir("/bureau/incidents/ajouter", { incident: panneau.incident, implique: { inscription: t.inscription, role, commentaire: null } }) : choisir(t))}>{t.libelle}</button></li>
        {/each}
      </ul>
    {/if}
  </div>
{/snippet}

{#snippet formulaireSignaler()}
  <Fenetre fermer={() => (signalement = false)}>
    <form
      class="formulaire incident-form"
      onsubmit={(e) => {
        e.preventDefault();
        if (pret) signaler();
      }}
    >
      <header class="entete">
        <span class="pastille-icone"><ShieldAlert size={24} /></span>
        <div>
          <h1>Signaler un incident</h1>
          <p>Ce qui s'est passé reste dans l'école : les familles n'en voient jamais le récit.</p>
        </div>
      </header>
      <div class="corps incident-corps">
        <div class="incident-champs">
          <span class="incident-large">
            <label class="etiquette" for="type-incident">Type de faute</label>
            <span class="saisie">
              <Flag size={18} />
              <select id="type-incident" bind:value={typeFaute}>
                <option value="">Choisir…</option>
                {#each v!.types as t (t.code)}<option value={t.code}>{t.libelle}</option>{/each}
              </select>
            </span>
          </span>
          <span>
            <label class="etiquette" for="date-incident">Date</label>
            <span class="saisie"><CalendarDays size={18} /><input id="date-incident" type="date" bind:value={date} max={v!.aujourd_hui} /></span>
          </span>
          <span>
            <label class="etiquette" for="heure-incident">Heure <span class="doux">facultatif</span></label>
            <span class="saisie"><Clock size={18} /><input id="heure-incident" type="time" bind:value={heure} /></span>
          </span>
          <span class="incident-large">
            <label class="etiquette" for="lieu-incident">Lieu <span class="doux">facultatif</span></label>
            <span class="saisie"><MapPin size={18} /><input id="lieu-incident" bind:value={lieu} autocomplete="off" placeholder="Par exemple : cour de récréation" /></span>
          </span>
        </div>
        <label class="etiquette" for="texte-incident"><TextQuote size={16} /> Ce qui s'est passé</label>
        <textarea id="texte-incident" class="ecrire-texte" rows="3" bind:value={description} placeholder="Les faits constatés, simplement."></textarea>

        <span class="etiquette incident-etiquette"><Users size={16} /> Qui était là <span class="doux">facultatif</span></span>
        {@render roles()}
        {@render chercheur()}
        {#if choisis.length}
          <ul class="incident-choisis">
            {#each choisis as c, k (c.inscription)}
              <li>
                <span class={["incident-role", c.role]}>{v!.roles.find((r) => r.code === c.role)?.libelle}</span>
                <span>{c.libelle}</span>
                <button type="button" class="lien" aria-label={`Retirer ${c.libelle}`} onclick={() => choisis.splice(k, 1)}><X size={15} /></button>
              </li>
            {/each}
          </ul>
        {/if}
        {#if refus}<Refus message={refus} />{/if}
        <div class="panneau-actions">
          <button type="button" class="secondaire" disabled={envoi} onclick={() => (signalement = false)}><X size={16} /> Annuler</button>
          <button class="principal" disabled={!pret || envoi}>{envoi ? "…" : "Signaler"}</button>
        </div>
      </div>
    </form>
  </Fenetre>
{/snippet}

{#snippet panneauLigne(l: LigneIncident)}
  {#if panneau?.quoi === "ecrire"}
    <form
      class="panneau-suivi"
      onsubmit={(e) => {
        e.preventDefault();
        agir("/bureau/incidents/ecrire", { inscription: panneau!.inscription, contenu });
      }}
    >
      <h3>Écrire au tuteur · {l.titre}</h3>
      <label class="etiquette" for="message-incident">Message aux tuteurs</label>
      <textarea id="message-incident" rows="3" bind:value={contenu}></textarea>
      {#if refus}<Refus message={refus} />{/if}
      <div class="panneau-actions">
        <button type="button" class="secondaire" onclick={() => (panneau = null)}><X size={16} /> Annuler</button>
        <button class="principal" disabled={envoi || !contenu.trim()}><Send size={16} /> Envoyer</button>
      </div>
    </form>
  {:else}
    <div class="panneau-suivi">
      <h3>Ajouter un élève · {l.titre}</h3>
      {@render roles()}
      {@render chercheur()}
      {#if refus}<Refus message={refus} />{/if}
      <div class="panneau-actions">
        <button type="button" class="secondaire" onclick={() => (panneau = null)}><X size={16} /> Fermer</button>
      </div>
    </div>
  {/if}
{/snippet}
