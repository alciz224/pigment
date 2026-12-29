<script lang="ts">
  // « Conseils de discipline » (B17, D-075) : noter un conseil tenu (tuteur convoqué au moins
  // la veille, élève entendu, avis motivé : D117, D124) et suivre la sanction proposée,
  // prononcée ensuite depuis « Sanctions ». Le moteur rédige tout.
  import { onMount, tick } from "svelte";
  import { moteur, phrase, sessionFinie as finie } from "../lib/moteur";
  import type { EcranConseils, EleveTrouveConseil, GroupeConseil } from "../lib/types";
  import Refus from "../composants/Refus.svelte";
  import Fait from "../composants/Fait.svelte";
  import Fenetre from "../composants/Fenetre.svelte";
  import Landmark from "@lucide/svelte/icons/landmark";
  import Hourglass from "@lucide/svelte/icons/hourglass";
  import CheckCheck from "@lucide/svelte/icons/check-check";
  import ListChecks from "@lucide/svelte/icons/list-checks";
  import Search from "@lucide/svelte/icons/search";
  import School from "@lucide/svelte/icons/school";
  import FilterX from "@lucide/svelte/icons/filter-x";
  import SearchX from "@lucide/svelte/icons/search-x";
  import CircleCheck from "@lucide/svelte/icons/circle-check";
  import Info from "@lucide/svelte/icons/info";
  import CalendarDays from "@lucide/svelte/icons/calendar-days";
  import CalendarCheck from "@lucide/svelte/icons/calendar-check";
  import UsersRound from "@lucide/svelte/icons/users-round";
  import UserRound from "@lucide/svelte/icons/user-round";
  import UserCheck from "@lucide/svelte/icons/user-check";
  import UserX from "@lucide/svelte/icons/user-x";
  import MessageSquareQuote from "@lucide/svelte/icons/message-square-quote";
  import Flag from "@lucide/svelte/icons/flag";
  import Gavel from "@lucide/svelte/icons/gavel";
  import IdCard from "@lucide/svelte/icons/id-card";
  import Plus from "@lucide/svelte/icons/plus";
  import ChevronLeft from "@lucide/svelte/icons/chevron-left";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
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

  let v = $state<EcranConseils | null>(null);
  let texte = $state("");
  let groupe = $state<GroupeConseil>("a_prononcer");
  let classe = $state("");
  let page = $state(1);
  let charge = $state(false);
  let refus = $state("");
  let envoi = $state(false);
  let formulaire = $state(false);
  let eleve = $state<EleveTrouveConseil | null>(null);
  let recherche = $state("");
  let trouves = $state<EleveTrouveConseil[]>([]);
  let incident = $state("");
  let date = $state("");
  let convoque = $state("");
  let membres = $state("");
  let present = $state(true);
  let entendu = $state(true);
  let avis = $state("");
  let propose = $state("");
  let lecture = 0;
  let minuterie: ReturnType<typeof setTimeout> | undefined;
  let minuterieEleve: ReturnType<typeof setTimeout> | undefined;

  const vue = () => ({ groupe, classe: classe || null, texte: texte.trim() || null, page });
  const pret = $derived(eleve !== null && date !== "" && convoque !== "" && membres.trim() !== "" && avis.trim() !== "");

  onMount(relire);

  async function relire() {
    const n = ++lecture;
    charge = true;
    const e = await lire<EcranConseils>("/bureau/conseils", { vue: vue() });
    if (n !== lecture) return;
    charge = false;
    if (e) poser(e);
  }
  function poser(e: EcranConseils) {
    v = e;
    page = e.page;
  }
  function chercher() {
    clearTimeout(minuterie);
    page = 1;
    minuterie = setTimeout(relire, 250);
  }
  function filtrer(g: GroupeConseil) {
    groupe = g;
    page = 1;
    relire();
  }
  function effacer() {
    texte = "";
    groupe = "a_prononcer";
    classe = "";
    page = 1;
    relire();
  }
  function aller(p: number) {
    page = p;
    relire();
  }

  async function ouvrirFormulaire() {
    formulaire = true;
    refus = "";
    eleve = null;
    recherche = "";
    trouves = [];
    incident = "";
    date = v?.aujourd_hui ?? "";
    convoque = v?.veille ?? "";
    membres = "";
    present = true;
    entendu = true;
    avis = "";
    propose = "";
    await tick();
    document.querySelector<HTMLElement>("#eleve-conseil")?.focus();
  }
  function chercherEleve() {
    clearTimeout(minuterieEleve);
    const t = recherche.trim();
    if (t.length < 2) {
      trouves = [];
      return;
    }
    minuterieEleve = setTimeout(async () => {
      trouves = (await lire<EleveTrouveConseil[]>("/bureau/conseils/chercher", { texte: t })) ?? [];
    }, 200);
  }
  async function choisir(t: EleveTrouveConseil) {
    eleve = t;
    incident = t.incidents[0]?.code ?? "";
    recherche = "";
    trouves = [];
    await tick();
    document.querySelector<HTMLElement>("#membres-conseil")?.focus();
  }

  async function tenir() {
    if (!eleve) return;
    envoi = true;
    refus = "";
    try {
      const e = await moteur.appeler<EcranConseils>("/bureau/conseils/tenir", {
        demande: {
          inscription: eleve.inscription,
          incident: incident || null,
          date,
          membres,
          tuteur_convoque_le: convoque,
          tuteur_present: present,
          eleve_entendu: entendu,
          avis,
          sanction_proposee: propose || null,
        },
      });
      groupe = propose ? "a_prononcer" : "tous";
      classe = "";
      texte = "";
      poser(e);
      formulaire = false;
    } catch (err) {
      if (finie(err)) sessionFinie();
      else refus = phrase(err);
    } finally {
      envoi = false;
    }
  }
</script>

{#if v}
  <header class="bandeau">
    <div>
      <h1>{v.titre}</h1>
      <p><Landmark size={17} /><span>{v.resume}</span></p>
    </div>
    {#if v.peut_tenir && !v.bloque}
      <button class="principal bandeau-bouton" onclick={ouvrirFormulaire}><Plus size={18} /> Noter un conseil</button>
    {/if}
  </header>

  {#if v.bloque}
    <div class="vide"><Info size={34} /><p>{v.bloque}</p></div>
  {:else}
    {#if formulaire}
      {@render formulaireConseil()}
    {/if}

    <ul class="cartes-filtre cartes-suivi" aria-label="Filtres">
      {#each v.cartes as c, i (c.groupe)}
        <li>
          <button class={["carte-filtre", c.ton, c.actif && "actif"]} aria-pressed={c.actif} onclick={() => filtrer(c.groupe)}>
            <span class="carte-filtre-tete">
              {#if i === 0}<Hourglass size={17} />{:else if i === 1}<CheckCheck size={17} />{:else}<ListChecks size={17} />{/if}
              {c.titre}
            </span>
            <span class="carte-filtre-nombre">{c.nombre}</span>
            <span class="carte-filtre-detail">{c.detail}</span>
          </button>
        </li>
      {/each}
    </ul>

    {#if v.fait}<Fait texte={v.fait} de={v} />{/if}
    {#if refus && !formulaire}<Refus message={refus} />{/if}

    <section class={["feuille liste-suivi", charge && "charge"]}>
      <div class="outils">
        <label class="saisie outil-recherche">
          <Search size={18} />
          <input id="chercher-conseil" bind:value={texte} oninput={chercher} placeholder="Chercher un élève" autocomplete="off" aria-label="Chercher un élève" />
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

      {#if v.vide}
        <div class="vide-liste">
          {#if v.filtre}<SearchX size={34} />{:else}<CircleCheck size={34} />{/if}
          <p>{v.vide}</p>
          {#if v.filtre}<button class="secondaire" onclick={effacer}>Effacer les filtres</button>{/if}
        </div>
      {:else}
        <ul class="suivi-lignes" aria-label="Conseils">
          {#each v.lignes as l (l.conseil)}
            <li class="suivi-ligne conseil-ligne" data-eleve={l.nom_affiche}>
              <div class="incident-tete">
                <span class="incident-pictogramme"><Landmark size={20} /></span>
                <span class="ev-texte">
                  <span class="ev-titre">{l.nom_affiche}</span>
                  <span class="doux">{l.classe}</span>
                </span>
                <span class="incident-pastilles"><span class={["pastille", l.ton]}>{l.suite}</span></span>
              </div>
              <p class="sanction-quoi"><strong>{l.titre}</strong></p>
              <p class="doux conseil-membres"><UsersRound size={15} /> {l.membres}</p>
              <p class="conseil-faits">
                <span class={["conseil-fait", l.tuteur_present ? "oui" : "non"]}><CalendarCheck size={15} /> {l.tuteur}</span>
                <span class={["conseil-fait", l.entendu ? "oui" : "non"]}>{#if l.entendu}<UserCheck size={15} />{:else}<UserX size={15} />{/if} {l.eleve_entendu}</span>
              </p>
              <blockquote class="conseil-avis"><MessageSquareQuote size={16} /> <span>{l.avis}</span></blockquote>
              <div class="suivi-actions">
                <span class="conseil-proposition"><Gavel size={16} /> {l.proposition}</span>
                {#if l.peut_prononcer && visibles.includes("conduite.sanctions")}
                  <button class="principal" onclick={() => ouvrir("conduite.sanctions", l.inscription)}><Gavel size={16} /> Prononcer</button>
                {/if}
                {#if visibles.includes("eleves.fiche") || visibles.includes("eleves.trouver")}
                  <button class="lien" onclick={() => ouvrir("eleves.fiche", undefined, l.eleve)}><IdCard size={16} /> Fiche</button>
                {/if}
              </div>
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

{#snippet formulaireConseil()}
  <Fenetre fermer={() => (formulaire = false)}>
    <form
      class="formulaire incident-form"
      onsubmit={(e) => {
        e.preventDefault();
        if (pret) tenir();
      }}
    >
      <header class="entete">
        <span class="pastille-icone"><Landmark size={24} /></span>
        <div>
          <h1>Noter un conseil de discipline</h1>
          <p>Le conseil propose ; la sanction se prononce ensuite, par qui en a le droit.</p>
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
              <input id="eleve-conseil" bind:value={recherche} oninput={chercherEleve} placeholder="Nom ou matricule" autocomplete="off" aria-label="Chercher un élève" />
            </span>
            {#if trouves.length}
              <ul class="ecrire-trouves">
                {#each trouves as t (t.inscription)}<li><button type="button" onclick={() => choisir(t)}>{t.libelle}</button></li>{/each}
              </ul>
            {/if}
          </div>
        {/if}

        <div class="incident-champs sanction-champs">
          {#if eleve && eleve.incidents.length}
            <span class="incident-large">
              <label class="etiquette" for="incident-conseil">Suite à l'incident <span class="doux">facultatif</span></label>
              <span class="saisie">
                <Flag size={18} />
                <select id="incident-conseil" bind:value={incident}>
                  <option value="">Aucun : un ensemble de faits</option>
                  {#each eleve.incidents as i (i.code)}<option value={i.code}>{i.libelle}</option>{/each}
                </select>
              </span>
            </span>
          {/if}
          <span>
            <label class="etiquette" for="date-conseil">Tenu le</label>
            <span class="saisie"><CalendarDays size={18} /><input id="date-conseil" type="date" bind:value={date} max={v!.aujourd_hui} /></span>
          </span>
          <span>
            <label class="etiquette" for="convoque-conseil">Tuteur convoqué le <span class="doux">au moins la veille</span></label>
            <span class="saisie"><CalendarCheck size={18} /><input id="convoque-conseil" type="date" bind:value={convoque} max={date || v!.aujourd_hui} /></span>
          </span>
        </div>
        <label class="etiquette" for="membres-conseil"><UsersRound size={16} /> Membres présents</label>
        <span class="saisie"><UsersRound size={18} /><input id="membres-conseil" bind:value={membres} autocomplete="off" placeholder="Par exemple : directeur, censeur, titulaire de la classe" /></span>
        <div class="conseil-cases">
          <label class="sanction-informe"><input type="checkbox" bind:checked={present} /> Le tuteur était présent</label>
          <label class="sanction-informe"><input type="checkbox" bind:checked={entendu} /> L'élève a pu s'expliquer</label>
        </div>
        <label class="etiquette" for="avis-conseil"><MessageSquareQuote size={16} /> Avis motivé du conseil</label>
        <textarea id="avis-conseil" class="ecrire-texte" rows="3" bind:value={avis} placeholder="Ce que le conseil retient, et pourquoi."></textarea>
        <label class="etiquette" for="propose-conseil"><Gavel size={16} /> Sanction proposée <span class="doux">facultatif</span></label>
        <span class="saisie">
          <Gavel size={18} />
          <select id="propose-conseil" bind:value={propose}>
            <option value="">Aucune</option>
            {#each v!.types as t (t.code)}<option value={t.code}>{t.libelle}</option>{/each}
          </select>
        </span>
        {#if refus}<Refus message={refus} />{/if}
        <div class="panneau-actions">
          <button type="button" class="secondaire" disabled={envoi} onclick={() => (formulaire = false)}><X size={16} /> Annuler</button>
          <button class="principal" disabled={!pret || envoi}>{envoi ? "…" : "Noter le conseil"}</button>
        </div>
      </div>
    </form>
  </Fenetre>
{/snippet}
