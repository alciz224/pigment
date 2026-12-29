<script lang="ts">
  // « Sanctions » (B16, D-074) : prononcer selon son niveau (D116), noter le tuteur informé
  // (D117), annuler avec un motif (D123), trancher un recours (D-042, point 7) ; les seuils
  // atteints sont une alerte, jamais une sanction (D119). Le moteur rédige tout.
  import { onMount, tick } from "svelte";
  import Alertes from "../composants/Alertes.svelte";
  import { moteur, phrase, sessionFinie as finie } from "../lib/moteur";
  import type {
    EcranSanctions,
    EleveTrouveSanction,
    GroupeSanction,
    LigneSanction,
    MoyenInformation,
  } from "../lib/types";
  import Refus from "../composants/Refus.svelte";
  import Fait from "../composants/Fait.svelte";
  import Fenetre from "../composants/Fenetre.svelte";
  import Gavel from "@lucide/svelte/icons/gavel";
  import BellRing from "@lucide/svelte/icons/bell-ring";
  import Clock from "@lucide/svelte/icons/clock";
  import CheckCheck from "@lucide/svelte/icons/check-check";
  import CircleX from "@lucide/svelte/icons/circle-x";
  import ListChecks from "@lucide/svelte/icons/list-checks";
  import Search from "@lucide/svelte/icons/search";
  import School from "@lucide/svelte/icons/school";
  import FilterX from "@lucide/svelte/icons/filter-x";
  import SearchX from "@lucide/svelte/icons/search-x";
  import CircleCheck from "@lucide/svelte/icons/circle-check";
  import Info from "@lucide/svelte/icons/info";
  import CalendarDays from "@lucide/svelte/icons/calendar-days";
  import TextQuote from "@lucide/svelte/icons/text-quote";
  import Flag from "@lucide/svelte/icons/flag";
  import Scale from "@lucide/svelte/icons/scale";
  import PhoneCall from "@lucide/svelte/icons/phone-call";
  import Undo2 from "@lucide/svelte/icons/undo-2";
  import ThumbsUp from "@lucide/svelte/icons/thumbs-up";
  import ThumbsDown from "@lucide/svelte/icons/thumbs-down";
  import Eye from "@lucide/svelte/icons/eye";
  import EyeOff from "@lucide/svelte/icons/eye-off";
  import IdCard from "@lucide/svelte/icons/id-card";
  import UserRound from "@lucide/svelte/icons/user-round";
  import Plus from "@lucide/svelte/icons/plus";
  import ChevronLeft from "@lucide/svelte/icons/chevron-left";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import X from "@lucide/svelte/icons/x";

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
    pour?: string;
  } = $props();

  type Quoi = "informer" | "annuler" | "refuser";
  let v = $state<EcranSanctions | null>(null);
  let texte = $state("");
  let groupe = $state<GroupeSanction>("a_suivre");
  let classe = $state("");
  let page = $state(1);
  let charge = $state(false);
  let refus = $state("");
  let envoi = $state(false);
  let formulaire = $state(false);
  let panneau = $state<{ sanction: string; quoi: Quoi } | null>(null);
  // Le formulaire « Prononcer ».
  let eleve = $state<EleveTrouveSanction | null>(null);
  let recherche = $state("");
  let trouves = $state<EleveTrouveSanction[]>([]);
  let typeSanction = $state("");
  let incident = $state("");
  let conseil = $state("");
  let motif = $state("");
  let debut = $state("");
  let fin = $state("");
  let informe = $state(false);
  let informeLe = $state("");
  let moyen = $state<MoyenInformation>("appel");
  // Les panneaux d'une ligne.
  let texteLigne = $state("");
  let lecture = 0;
  let minuterie: ReturnType<typeof setTimeout> | undefined;
  let minuterieEleve: ReturnType<typeof setTimeout> | undefined;

  const vue = () => ({ groupe, classe: classe || null, texte: texte.trim() || null, page });
  const choisi = $derived(v?.types.find((t) => t.code === typeSanction) ?? null);
  const pret = $derived(eleve !== null && choisi !== null && motif.trim() !== "" && (!choisi.dates || debut !== ""));

  onMount(async () => {
    await relire();
    // Ouvert depuis un autre écran (un conseil de discipline) : le formulaire, l'élève choisi.
    if (pour && v?.peut_prononcer) {
      const e = await lire<EleveTrouveSanction>("/bureau/sanctions/eleve", { inscription: pour });
      if (e) ouvrirFormulaire(e);
    }
  });

  async function relire() {
    const n = ++lecture;
    charge = true;
    const e = await lire<EcranSanctions>("/bureau/sanctions", { vue: vue() });
    if (n !== lecture) return;
    charge = false;
    if (e) poser(e);
  }
  function poser(e: EcranSanctions) {
    v = e;
    page = e.page;
  }
  function chercher() {
    clearTimeout(minuterie);
    page = 1;
    minuterie = setTimeout(relire, 250);
  }
  function filtrer(g: GroupeSanction) {
    groupe = g;
    page = 1;
    panneau = null;
    relire();
  }
  function effacer() {
    texte = "";
    groupe = "a_suivre";
    classe = "";
    page = 1;
    relire();
  }
  function aller(p: number) {
    page = p;
    relire();
  }

  async function ouvrirFormulaire(choix?: EleveTrouveSanction) {
    formulaire = true;
    panneau = null;
    refus = "";
    eleve = choix ?? null;
    recherche = "";
    trouves = [];
    typeSanction = "";
    incident = choix?.incidents[0]?.code ?? "";
    conseil = choix?.conseils[0]?.code ?? "";
    motif = "";
    debut = "";
    fin = "";
    informe = false;
    informeLe = v?.aujourd_hui ?? "";
    moyen = "appel";
    await tick();
    document.querySelector<HTMLElement>(choix ? "#type-sanction" : "#eleve-sanction")?.focus();
  }
  function chercherEleve() {
    clearTimeout(minuterieEleve);
    const t = recherche.trim();
    if (t.length < 2) {
      trouves = [];
      return;
    }
    minuterieEleve = setTimeout(async () => {
      trouves = (await lire<EleveTrouveSanction[]>("/bureau/sanctions/chercher", { texte: t })) ?? [];
    }, 200);
  }
  async function choisir(t: EleveTrouveSanction) {
    eleve = t;
    incident = t.incidents[0]?.code ?? "";
    conseil = t.conseils[0]?.code ?? "";
    recherche = "";
    trouves = [];
    await tick();
    document.querySelector<HTMLElement>("#type-sanction")?.focus();
  }

  async function ouvrirPanneau(l: LigneSanction, quoi: Quoi) {
    panneau = { sanction: l.sanction, quoi };
    formulaire = false;
    refus = "";
    texteLigne = "";
    informeLe = v?.aujourd_hui ?? "";
    moyen = "appel";
    await tick();
    document.querySelector<HTMLElement>(quoi === "informer" ? "#moyen-ligne" : "#texte-ligne")?.focus();
  }

  async function agir(chemin: string, corps: object, avecVue = true) {
    envoi = true;
    refus = "";
    try {
      poser(await moteur.appeler<EcranSanctions>(chemin, avecVue ? { vue: vue(), ...corps } : corps));
      panneau = null;
    } catch (err) {
      if (finie(err)) sessionFinie();
      else refus = phrase(err);
    } finally {
      envoi = false;
    }
  }

  async function prononcer() {
    if (!eleve || !choisi) return;
    envoi = true;
    refus = "";
    try {
      const e = await moteur.appeler<EcranSanctions>("/bureau/sanctions/prononcer", {
        demande: {
          inscription: eleve.inscription,
          type_sanction: choisi.code,
          incident: incident || null,
          motif,
          date_debut: choisi.dates ? debut || null : null,
          date_fin: choisi.dates && !choisi.definitive ? fin || debut || null : null,
          informe_le: choisi.tuteur && informe ? informeLe || null : null,
          moyen: choisi.tuteur && informe ? moyen : null,
          conseil: conseil || null,
        },
      });
      groupe = "toutes";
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
      <p><Gavel size={17} /><span>{v.resume}</span></p>
    </div>
    {#if v.peut_prononcer && !v.bloque}
      <button class="principal bandeau-bouton" onclick={() => ouvrirFormulaire()}><Plus size={18} /> Prononcer une sanction</button>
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
          <button class="principal" disabled={envoi} onclick={() => agir("/bureau/sanctions/adopter", {}, false)}><ListChecks size={17} /> Prendre la liste proposée</button>
        {/if}
      </div>
    {/if}
    <Alertes
      alertes={v.alertes}
      suite={v.alertes_suite}
      prononcer={v.peut_prononcer ? (a) => ouvrirFormulaire({ inscription: a.inscription, libelle: a.libelle, incidents: [], conseils: [] }) : undefined}
    />

    {#if formulaire}
      {@render formulairePrononcer()}
    {/if}

    {#if v.cartes.length}
      <ul class="cartes-filtre cartes-suivi" aria-label="Filtres">
        {#each v.cartes as c, i (c.groupe)}
          <li>
            <button class={["carte-filtre", c.ton, c.actif && "actif"]} aria-pressed={c.actif} onclick={() => filtrer(c.groupe)}>
              <span class="carte-filtre-tete">
                {#if i === 0}<BellRing size={17} />{:else if i === 1}<Clock size={17} />{:else if i === 2}<CheckCheck size={17} />{:else if i === 3}<CircleX size={17} />{:else}<ListChecks size={17} />{/if}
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
    {#if refus && !panneau && !formulaire}<Refus message={refus} />{/if}

    <section class={["feuille liste-suivi", charge && "charge"]}>
      {#if v.cartes.length}
        <div class="outils">
          <label class="saisie outil-recherche">
            <Search size={18} />
            <input id="chercher-sanction" bind:value={texte} oninput={chercher} placeholder="Chercher un élève ou une sanction" autocomplete="off" aria-label="Chercher une sanction" />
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
        <ul class="suivi-lignes" aria-label="Sanctions">
          {#each v.lignes as l (l.sanction)}
            <li class="suivi-ligne sanction-ligne" data-eleve={l.nom_affiche}>
              <div class="incident-tete">
                <span class={["incident-pictogramme", l.ton_niveau]}><Gavel size={20} /></span>
                <span class="ev-texte">
                  <span class="ev-titre">{l.nom_affiche}</span>
                  <span class="doux">{l.classe}</span>
                </span>
                <span class="incident-pastilles">
                  <span class={["pastille", l.ton_niveau]}>{l.niveau}</span>
                  <span class={["pastille", l.ton]}>{l.etat}</span>
                </span>
              </div>
              <p class="sanction-quoi">
                <strong>{l.titre}</strong>
                {#if l.quand}<span class="doux"><CalendarDays size={14} /> {l.quand}</span>{/if}
              </p>
              <p class="incident-description">{l.motif}</p>
              <p class="doux sanction-infos">
                <span>{l.decidee}</span>
                <span class="sanction-visible">{#if l.visible.startsWith("Visible")}<Eye size={14} />{:else}<EyeOff size={14} />{/if} {l.visible}</span>
              </p>
              {#if l.tuteur}
                <p class={["sanction-tuteur", l.tuteur_a_informer && "a-informer"]}><PhoneCall size={15} /> {l.tuteur}</p>
              {/if}
              {#if l.annulation}<p class="doux sanction-annulation"><CircleX size={15} /> {l.annulation}</p>{/if}
              {#if l.recours}
                <div class="sanction-recours">
                  <p><Scale size={16} /> {l.recours.texte}</p>
                  {#if l.recours.peut_trancher}
                    <div class="suivi-actions">
                      <button class="principal" disabled={envoi} onclick={() => agir("/bureau/sanctions/trancher", { demande: l.recours!.demande, accepter: true, reponse: null })}><ThumbsUp size={16} /> Accepter (annule la sanction)</button>
                      <button class="secondaire" onclick={() => ouvrirPanneau(l, "refuser")}><ThumbsDown size={16} /> Refuser</button>
                    </div>
                  {/if}
                </div>
              {/if}

              <div class="suivi-actions">
                {#if l.peut_informer}
                  <button class={l.tuteur_a_informer ? "principal" : "secondaire"} onclick={() => ouvrirPanneau(l, "informer")}><PhoneCall size={16} /> Tuteur informé</button>
                {/if}
                {#if l.peut_annuler}
                  <button class="secondaire" onclick={() => ouvrirPanneau(l, "annuler")}><Undo2 size={16} /> Annuler</button>
                {/if}
                {#if visibles.includes("eleves.fiche") || visibles.includes("eleves.trouver")}
                  <button class="lien" onclick={() => ouvrir("eleves.fiche", undefined, l.eleve)}><IdCard size={16} /> Fiche</button>
                {/if}
              </div>

              {#if panneau?.sanction === l.sanction}
                {@render panneauLigne(l, panneau.quoi)}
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

{#snippet formulairePrononcer()}
  <Fenetre fermer={() => (formulaire = false)}>
    <form
      class="formulaire incident-form"
      onsubmit={(e) => {
        e.preventDefault();
        if (pret) prononcer();
      }}
    >
      <header class="entete">
        <span class="pastille-icone"><Gavel size={24} /></span>
        <div>
          <h1>Prononcer une sanction</h1>
          <p>Elle ne s'efface jamais : une erreur s'annule avec un motif.</p>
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
              <input id="eleve-sanction" bind:value={recherche} oninput={chercherEleve} placeholder="Nom ou matricule" autocomplete="off" aria-label="Chercher un élève" />
            </span>
            {#if trouves.length}
              <ul class="ecrire-trouves">
                {#each trouves as t (t.inscription)}<li><button type="button" onclick={() => choisir(t)}>{t.libelle}</button></li>{/each}
              </ul>
            {/if}
          </div>
        {/if}

        <div class="incident-champs sanction-champs">
          <span class="incident-large">
            <label class="etiquette" for="type-sanction">Sanction</label>
            <span class="saisie">
              <Gavel size={18} />
              <select id="type-sanction" bind:value={typeSanction}>
                <option value="">Choisir…</option>
                {#each v!.types as t (t.code)}<option value={t.code}>{t.libelle}</option>{/each}
              </select>
            </span>
            {#if choisi}<span class="doux sanction-aide">{choisi.aide}</span>{/if}
          </span>
          {#if eleve && eleve.incidents.length}
            <span class="incident-large">
              <label class="etiquette" for="incident-sanction">Suite à l'incident <span class="doux">facultatif</span></label>
              <span class="saisie">
                <Flag size={18} />
                <select id="incident-sanction" bind:value={incident}>
                  <option value="">Aucun : un ensemble de faits</option>
                  {#each eleve.incidents as i (i.code)}<option value={i.code}>{i.libelle}</option>{/each}
                </select>
              </span>
            </span>
          {/if}
          {#if choisi && eleve && (choisi.definitive || eleve.conseils.length)}
            <span class="incident-large">
              <label class="etiquette" for="conseil-sanction">Suite au conseil de discipline{#if !choisi.definitive} <span class="doux">facultatif</span>{/if}</label>
              <span class="saisie">
                <Scale size={18} />
                <select id="conseil-sanction" bind:value={conseil}>
                  <option value="">{choisi.definitive ? "Choisir…" : "Aucun"}</option>
                  {#each eleve.conseils as c (c.code)}<option value={c.code}>{c.libelle}</option>{/each}
                </select>
              </span>
            </span>
          {/if}
          {#if choisi?.dates}
            <span>
              <label class="etiquette" for="debut-sanction">{choisi.definitive ? "Premier jour d'exclusion" : "Du"}</label>
              <span class="saisie"><CalendarDays size={18} /><input id="debut-sanction" type="date" bind:value={debut} /></span>
            </span>
            {#if !choisi.definitive}
              <span>
                <label class="etiquette" for="fin-sanction">Au <span class="doux">même jour si vide</span></label>
                <span class="saisie"><CalendarDays size={18} /><input id="fin-sanction" type="date" bind:value={fin} min={debut} /></span>
              </span>
            {/if}
          {/if}
        </div>

        <label class="etiquette" for="motif-sanction"><TextQuote size={16} /> Motif</label>
        <textarea id="motif-sanction" class="ecrire-texte" rows="2" bind:value={motif} placeholder="Ce qui justifie la sanction, simplement."></textarea>

        {#if choisi?.tuteur}
          <label class="sanction-informe"><input type="checkbox" bind:checked={informe} /> Le tuteur est déjà informé</label>
          {#if informe}
            <div class="incident-champs sanction-champs">
              <span>
                <label class="etiquette" for="informe-sanction">Le</label>
                <span class="saisie"><CalendarDays size={18} /><input id="informe-sanction" type="date" bind:value={informeLe} max={v!.aujourd_hui} /></span>
              </span>
              <span class="incident-large">
                <label class="etiquette" for="moyen-sanction">Par</label>
                <span class="saisie">
                  <PhoneCall size={18} />
                  <select id="moyen-sanction" bind:value={moyen}>
                    {#each v!.moyens as mo (mo.code)}<option value={mo.code}>{mo.libelle}</option>{/each}
                  </select>
                </span>
              </span>
            </div>
          {/if}
        {/if}
        {#if refus}<Refus message={refus} />{/if}
        <div class="panneau-actions">
          <button type="button" class="secondaire" disabled={envoi} onclick={() => (formulaire = false)}><X size={16} /> Annuler</button>
          <button class="principal" disabled={!pret || envoi}>{envoi ? "…" : "Prononcer"}</button>
        </div>
      </div>
    </form>
  </Fenetre>
{/snippet}

{#snippet panneauLigne(l: LigneSanction, quoi: Quoi)}
  <form
    class="panneau-suivi"
    onsubmit={(e) => {
      e.preventDefault();
      if (quoi === "informer")
        agir("/bureau/sanctions/informer", { sanction: l.sanction, version: l.version, information: { le: informeLe, moyen } });
      else if (quoi === "annuler") agir("/bureau/sanctions/annuler", { sanction: l.sanction, version: l.version, motif: texteLigne });
      else agir("/bureau/sanctions/trancher", { demande: l.recours!.demande, accepter: false, reponse: texteLigne.trim() || null });
    }}
  >
    {#if quoi === "informer"}
      <h3>Tuteur informé · {l.nom_affiche}, {l.titre.toLowerCase()}</h3>
      <div class="suivi-champs">
        <span>
          <label for="jour-ligne">Le</label>
          <input id="jour-ligne" type="date" bind:value={informeLe} max={v!.aujourd_hui} />
        </span>
        <span>
          <label for="moyen-ligne">Par</label>
          <select id="moyen-ligne" bind:value={moyen}>
            {#each v!.moyens as mo (mo.code)}<option value={mo.code}>{mo.libelle}</option>{/each}
          </select>
        </span>
      </div>
    {:else}
      <h3>{quoi === "annuler" ? "Annuler la sanction" : "Refuser le recours"} · {l.nom_affiche}, {l.titre.toLowerCase()}</h3>
      <label for="texte-ligne">{quoi === "annuler" ? "Pourquoi l'annuler" : "Réponse au parent"}</label>
      <textarea id="texte-ligne" rows="2" bind:value={texteLigne} placeholder={quoi === "annuler" ? "Par exemple : erreur d'élève" : "Elle est lue sur le portail."}></textarea>
    {/if}
    {#if refus}<Refus message={refus} />{/if}
    <div class="panneau-actions">
      <button type="button" class="secondaire" onclick={() => (panneau = null)}><X size={16} /> Fermer</button>
      <button class={["principal", quoi === "annuler" && "danger"]} disabled={envoi}>
        {#if quoi === "informer"}<PhoneCall size={16} /> Enregistrer{:else if quoi === "annuler"}<Undo2 size={16} /> Annuler la sanction{:else}<ThumbsDown size={16} /> Refuser le recours{/if}
      </button>
    </div>
  </form>
{/snippet}
