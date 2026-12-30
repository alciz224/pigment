<script lang="ts">
  // « Départs et exeats » (B49, D-109) : ceux qui ne viennent plus, noter où va l'élève, son
  // exeat à imprimer et son dossier à enregistrer sur une clé USB. Le moteur dit ce qui est
  // possible pour chacun, propose la date et rédige tout.
  import { onMount, tick } from "svelte";
  import { moteur, phrase, sessionFinie as finie } from "../lib/moteur";
  import type {
    EcranDeparts,
    EleveDepart,
    FeuilleDepart,
    FicheDepart,
    GroupeDepart,
    PapierExeat,
    RaisonDepart,
  } from "../lib/types";
  import Refus from "../composants/Refus.svelte";
  import Fait from "../composants/Fait.svelte";
  import Fenetre from "../composants/Fenetre.svelte";
  import DoorOpen from "@lucide/svelte/icons/door-open";
  import CircleCheck from "@lucide/svelte/icons/circle-check";
  import CircleHelp from "@lucide/svelte/icons/circle-question-mark";
  import FileText from "@lucide/svelte/icons/file-text";
  import UserRoundX from "@lucide/svelte/icons/user-round-x";
  import UserRound from "@lucide/svelte/icons/user-round";
  import School from "@lucide/svelte/icons/school";
  import CalendarDays from "@lucide/svelte/icons/calendar-days";
  import CalendarClock from "@lucide/svelte/icons/calendar-clock";
  import TextQuote from "@lucide/svelte/icons/text-quote";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import FolderOpen from "@lucide/svelte/icons/folder-open";
  import Info from "@lucide/svelte/icons/info";
  import Phone from "@lucide/svelte/icons/phone";
  import Plus from "@lucide/svelte/icons/plus";
  import Search from "@lucide/svelte/icons/search";
  import SearchX from "@lucide/svelte/icons/search-x";
  import FilterX from "@lucide/svelte/icons/filter-x";
  import Printer from "@lucide/svelte/icons/printer";
  import Save from "@lucide/svelte/icons/save";
  import Undo from "@lucide/svelte/icons/undo-2";
  import Check from "@lucide/svelte/icons/check";
  import X from "@lucide/svelte/icons/x";
  import ChevronLeft from "@lucide/svelte/icons/chevron-left";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";

  let {
    lire,
    ouvrir,
    visibles,
    sessionFinie,
    pour,
  }: {
    lire: <T>(chemin: string, corps?: object) => Promise<T | null>;
    ouvrir: (ecran: string, inscription?: string, eleve?: string) => void;
    visibles: string[];
    sessionFinie: () => void;
    // Depuis la fiche de l'élève : « Noter son départ » s'ouvre aussitôt.
    pour?: string;
  } = $props();

  let v = $state<EcranDeparts | null>(null);
  let groupe = $state<GroupeDepart | null>(null);
  let texte = $state("");
  let classe = $state("");
  let page = $state(1);
  let charge = $state(false);
  let refus = $state("");
  let envoi = $state(false);
  let fait = $state<{ texte: string } | null>(null);

  // Noter un départ.
  let formulaire = $state(false);
  let feuille = $state<FeuilleDepart | null>(null);
  let recherche = $state("");
  let trouves = $state<EleveDepart[]>([]);
  let cherche = $state(false);
  let raison = $state<RaisonDepart | null>(null);
  let date = $state("");
  let motif = $state("");
  let destination = $state("");

  // La fiche d'un départ.
  let fiche = $state<FicheDepart | null>(null);
  let annule = $state(false);
  let motifAnnulation = $state("");
  let aImprimer = $state<PapierExeat | null>(null);

  let lecture = 0;
  let minuterie: ReturnType<typeof setTimeout> | undefined;
  let minuterieEleve: ReturnType<typeof setTimeout> | undefined;

  const vue = () => ({ groupe, texte: texte.trim() || null, classe: classe || null, page });
  const pret = $derived(!!feuille && !!raison && (raison === "annee_prochaine" || date !== ""));

  onMount(async () => {
    await relire();
    if (pour) preparer(pour);
  });

  function poser(e: EcranDeparts) {
    v = e;
    page = e.page;
    groupe = e.cartes.find((c) => c.actif)?.groupe ?? null;
    if (e.fait) fait = { texte: e.fait };
  }
  async function relire() {
    const n = ++lecture;
    charge = true;
    const e = await lire<EcranDeparts>("/bureau/departs", { vue: vue() });
    if (n !== lecture) return;
    charge = false;
    if (e) poser(e);
  }
  function filtrer(g: GroupeDepart) {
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
    envoi = true;
    refus = "";
    try {
      return await moteur.appeler<T>(chemin, corps);
    } catch (err) {
      if (finie(err)) sessionFinie();
      else refus = phrase(err);
      return null;
    } finally {
      envoi = false;
    }
  }

  async function commencer() {
    fait = null;
    refus = recherche = "";
    feuille = null;
    fiche = null;
    trouves = [];
    cherche = false;
    formulaire = true;
    await tick();
    document.querySelector<HTMLElement>("#eleve-depart")?.focus();
  }
  function fermer() {
    formulaire = false;
    feuille = null;
    fiche = null;
    annule = false;
    refus = "";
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
      const l = (await lire<EleveDepart[]>("/bureau/departs/chercher", { texte: t })) ?? [];
      if (t !== recherche.trim()) return;
      trouves = l;
      cherche = true;
    }, 200);
  }
  // Déjà parti : sa fiche, d'où l'on réimprime, annule ou fait l'exeat.
  function choisir(t: EleveDepart) {
    if (t.parti) voir(t.inscription, t.transfert);
    else preparer(t.inscription);
  }
  async function preparer(inscription: string) {
    const f = await essayer<FeuilleDepart>("/bureau/departs/preparer", { inscription });
    if (!f) return;
    // Déjà parti, venu de sa fiche : son départ.
    if (pour && f.date_fixe && !fiche) return voir(f.inscription, f.transfert);
    feuille = f;
    raison = f.raisons.length === 1 ? f.raisons[0].raison : null;
    date = f.date;
    motif = f.motif;
    destination = recherche = "";
    trouves = [];
    fiche = null;
    formulaire = true;
  }
  async function enregistrerDepart() {
    if (!feuille || !raison) return;
    if (raison === "annee_prochaine") {
      if (await enregistrer({ fin_annee: feuille.inscription })) fermer();
      return;
    }
    lecture++;
    clearTimeout(minuterie);
    charge = false;
    const e = await essayer<EcranDeparts>("/bureau/departs/partir", {
      vue: vue(),
      demande: {
        inscription: feuille.inscription,
        raison,
        date: feuille.date_fixe ? null : date,
        motif: motif.trim() || null,
        destination: raison === "autre_ecole" ? destination.trim() || null : null,
      },
    });
    if (!e) return;
    // Le départ s'affiche seul dans sa liste ; en décidant, on reste sur la liste filtrée.
    if (groupe !== "a_decider") texte = classe = "";
    fermer();
    poser(e);
    if (e.ouvrir) voir(e.ouvrir.inscription, e.ouvrir.transfert);
  }

  async function voir(inscription: string, transfert: string | null) {
    const f = await essayer<FicheDepart>("/bureau/departs/voir", { inscription, transfert });
    if (!f) return;
    formulaire = false;
    feuille = null;
    annule = false;
    motifAnnulation = "";
    fiche = f;
  }
  async function annuler() {
    if (!fiche?.annulable) return;
    lecture++;
    const e = await essayer<EcranDeparts>("/bureau/departs/annuler", {
      vue: vue(),
      demande: {
        inscription: fiche.inscription,
        transfert: fiche.transfert,
        version: fiche.annulable.version,
        motif: motifAnnulation.trim() || null,
      },
    });
    if (!e) return;
    fermer();
    poser(e);
  }

  async function imprimer(transfert: string) {
    const p = await essayer<PapierExeat>("/bureau/departs/exeat", { transfert });
    if (!p) return;
    fermer();
    aImprimer = p;
    await tick();
    // Selon le poste, l'impression rend la main avant d'avoir lu la page : la feuille reste.
    window.print();
  }
  async function enregistrer(dossier: { transfert: string } | { fin_annee: string }): Promise<boolean> {
    const f = await essayer<{ nom: string; contenu: string }>("/bureau/departs/dossier", { dossier });
    if (!f) return false;
    fait = null;
    try {
      const nom = await moteur.enregistrer(f.nom, f.contenu);
      if (nom) fait = { texte: `Dossier enregistré : ${nom}` };
      return !!nom;
    } catch (err) {
      refus = phrase(err);
      return false;
    }
  }
</script>

{#if v}
  <header class="bandeau">
    <div>
      <h1>{v.titre}</h1>
      <p><DoorOpen size={17} /><span>{v.resume}</span></p>
    </div>
    {#if !v.bloque}
      <button class="principal bandeau-bouton" onclick={commencer}><Plus size={18} /> Noter un départ</button>
    {/if}
  </header>

  {#if v.bloque}
    <div class="vide"><Info size={34} /><p>{v.bloque}</p></div>
  {:else}
    {#if formulaire}{@render noter()}{:else if fiche}{@render depart(fiche)}{/if}

    <ul class="cartes-filtre cartes-suivi" aria-label="Filtres">
      {#each v.cartes as c (c.groupe)}
        <li>
          <button class={["carte-filtre", c.ton, c.actif && "actif"]} aria-pressed={c.actif} onclick={() => filtrer(c.groupe)}>
            <span class="carte-filtre-tete">
              {#if c.groupe === "a_decider"}<CircleHelp size={17} />{:else if c.groupe === "exeats"}<FileText size={17} />{:else if c.groupe === "arrets"}<UserRoundX size={17} />{:else}<DoorOpen size={17} />{/if}
              {c.titre}
            </span>
            <span class="carte-filtre-nombre">{c.nombre}</span>
            <span class="carte-filtre-detail">{c.detail}</span>
          </button>
        </li>
      {/each}
    </ul>

    {#if fait && !fiche}<Fait texte={fait.texte} de={fait} />{/if}
    {#if refus && !formulaire && !fiche}<Refus message={refus} />{/if}

    <section class={["feuille liste-suivi", charge && "charge"]}>
      <div class="outils">
        <label class="saisie outil-recherche">
          <Search size={18} />
          <input bind:value={texte} oninput={chercher} placeholder="Nom ou matricule" autocomplete="off" aria-label="Chercher" />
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
          {#if v.filtre}<SearchX size={34} />{:else}<DoorOpen size={34} />{/if}
          <p>{v.vide}</p>
          {#if v.filtre}<button class="secondaire" onclick={effacer}>Effacer les filtres</button>{/if}
        </div>
      {:else}
        <ul class="absent-lignes" aria-label="Départs">
          {#each v.lignes as l (l.inscription + (l.transfert ?? ""))}
            <li>
              <button class="depart-ligne" disabled={envoi} onclick={() => { fait = null; if (l.a_noter) preparer(l.inscription); else voir(l.inscription, l.transfert); }}>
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

{#if aImprimer}{@render exeat(aImprimer)}{/if}

{#snippet noter()}
  <Fenetre {fermer}>
    <form
      class="formulaire incident-form"
      onsubmit={(e) => {
        e.preventDefault();
        if (pret && !envoi) enregistrerDepart();
      }}
    >
      <header class="entete">
        <span class="pastille-icone"><DoorOpen size={24} /></span>
        <div>
          <h1>Noter un départ</h1>
          <p>Ses notes, ses bulletins et ses absences restent dans l'école.</p>
        </div>
      </header>
      <div class="corps incident-corps">
        <span class="etiquette incident-etiquette"><UserRound size={16} /> L'élève</span>
        {#if feuille}
          <div class="ecrire-eleve">
            <span>{feuille.nom_affiche} <span class="doux">{feuille.detail}</span></span>
            <button type="button" class="lien" onclick={commencer}>Changer</button>
          </div>
          {#if feuille.contact}<span class="depart-contact"><Phone size={16} /> {feuille.contact}</span>{/if}
          {#each feuille.signaux as s (s)}
            <div class="indispo-savoir absent-savoir depart-signal"><TriangleAlert size={18} /><span>{s}</span></div>
          {/each}
          {#if feuille.empeche}
            <div class="indispo-savoir absent-savoir depart-signal"><Info size={18} /><span>{feuille.empeche}</span></div>
          {:else}
            <span class="etiquette incident-etiquette" id="depart-raison">Que se passe-t-il ?</span>
            <div class="annee-modes depart-raisons" role="radiogroup" aria-labelledby="depart-raison">
              {#each feuille.raisons as r (r.raison)}
                <button type="button" class={["annee-mode", raison === r.raison && "choisie"]} role="radio" aria-checked={raison === r.raison} onclick={() => (raison = r.raison)}>
                  <strong>
                    {#if r.raison === "autre_ecole"}<School size={17} />{:else if r.raison === "arret"}<UserRoundX size={17} />{:else}<CalendarClock size={17} />{/if}
                    {r.titre}
                  </strong>
                  <span>{r.detail}</span>
                </button>
              {/each}
            </div>
            {#if raison && raison !== "annee_prochaine"}
              <div class="deux">
                {#if !feuille.date_fixe}
                  <span class="depart-champ">
                    <label class="etiquette" for="depart-date">Dernier jour à l'école</label>
                    <span class="saisie"><CalendarDays size={18} /><input id="depart-date" type="date" min={feuille.date_min} max={feuille.date_max} bind:value={date} /></span>
                    {#if feuille.aide_date}<small class="doux">{feuille.aide_date}</small>{/if}
                  </span>
                {/if}
                {#if raison === "autre_ecole"}
                  <span class="depart-champ">
                    <label class="etiquette" for="depart-ecole">Nouvelle école <span class="doux">(si connue)</span></label>
                    <span class="saisie"><School size={18} /><input id="depart-ecole" bind:value={destination} maxlength="200" autocomplete="off" /></span>
                  </span>
                {/if}
                <span class="depart-champ">
                  <label class="etiquette" for="depart-motif">Motif <span class="doux">(facultatif)</span></label>
                  <span class="saisie"><TextQuote size={18} /><input id="depart-motif" bind:value={motif} maxlength="500" placeholder="Déménagement…" autocomplete="off" /></span>
                </span>
              </div>
            {/if}
          {/if}
        {:else}
          <div class="ecrire-recherche depart-recherche">
            <span class="saisie">
              <Search size={18} />
              <input id="eleve-depart" bind:value={recherche} oninput={chercherEleve} placeholder="Nom ou matricule" autocomplete="off" aria-label="Chercher un élève" />
            </span>
            {#if trouves.length}
              <ul class="ecrire-trouves">
                {#each trouves as t (t.inscription)}<li><button type="button" disabled={envoi} onclick={() => choisir(t)}>{t.libelle}</button></li>{/each}
              </ul>
            {:else if cherche}
              <span class="doux">Aucun élève ne porte ce nom.</span>
            {/if}
          </div>
        {/if}

        {#if refus}<Refus message={refus} />{/if}
        <div class="panneau-actions">
          <button type="button" class="secondaire" disabled={envoi} onclick={fermer}><X size={16} /> Fermer</button>
          {#if feuille && !feuille.empeche}
            <button class="principal" disabled={!pret || envoi}>
              {#if envoi}…{:else if raison === "autre_ecole"}<FileText size={16} /> Faire l'exeat{:else if raison === "annee_prochaine"}<Save size={16} /> Enregistrer le dossier{:else}<Check size={16} /> Noter le départ{/if}
            </button>
          {/if}
        </div>
      </div>
    </form>
  </Fenetre>
{/snippet}

{#snippet depart(f: FicheDepart)}
  <Fenetre {fermer}>
    <div class="formulaire incident-form">
      <header class="entete">
        <span class="pastille-icone"><DoorOpen size={24} /></span>
        <div>
          <h1>{f.nom_affiche}</h1>
          <p>{f.detail}</p>
        </div>
      </header>
      <div class="corps incident-corps">
        <div><span class={["pastille", f.ton]}>{f.etat}</span></div>
        {#if f.alerte}<div class="indispo-savoir absent-savoir depart-signal"><TriangleAlert size={18} /><span>{f.alerte}</span></div>{/if}
        <dl class="etat-civil depart-lignes">
          {#each f.lignes as l (l.titre)}<dt>{l.titre}</dt><dd>{l.texte}</dd>{/each}
        </dl>
        {#if f.dossier.length}
          <div class="depart-dossier">
            <FolderOpen size={19} />
            <div>{#each f.dossier as d (d)}<p>{d}</p>{/each}</div>
          </div>
        {/if}
        {#if annule && f.annulable}
          <div class="annulation">
            <span>{f.annulable.phrase}</span>
            {#if f.annulable.motif}
              <label class="etiquette" for="depart-annulation">Pourquoi ?</label>
              <span class="saisie"><TextQuote size={18} /><input id="depart-annulation" bind:value={motifAnnulation} maxlength="500" autocomplete="off" /></span>
            {/if}
          </div>
        {/if}

        {#if refus}<Refus message={refus} />{:else if fait && !annule}<p class="depart-fait" role="status"><CircleCheck size={18} /> {fait.texte}</p>{/if}
        <div class="panneau-actions">
          {#if annule && f.annulable}
            <button type="button" class="secondaire" disabled={envoi} onclick={() => { annule = false; refus = ""; }}><X size={16} /> Non, garder</button>
            <button type="button" class="principal danger" disabled={envoi || (f.annulable.motif && !motifAnnulation.trim())} onclick={annuler}><Undo size={16} /> {f.annulable.bouton}</button>
          {:else}
            {#if f.annulable}<button type="button" class="lien danger depart-annuler" disabled={envoi} onclick={() => { annule = true; refus = ""; }}><Undo size={16} /> {f.annulable.bouton}</button>{/if}
            {#if f.peut_imprimer && f.transfert}
              <button type="button" class="secondaire" disabled={envoi} onclick={() => enregistrer({ transfert: f.transfert! })}><Save size={16} /> Enregistrer le dossier</button>
              <button type="button" class="principal" disabled={envoi} onclick={() => imprimer(f.transfert!)}><Printer size={16} /> Imprimer l'exeat</button>
            {:else}
              {#if visibles.includes("eleves.fiche")}<button type="button" class="secondaire" onclick={() => ouvrir("eleves.fiche", undefined, f.eleve)}><UserRound size={16} /> Voir l'élève</button>{/if}
              {#if f.peut_exeat}<button type="button" class="principal" disabled={envoi} onclick={() => preparer(f.inscription)}><FileText size={16} /> Faire son exeat</button>{/if}
            {/if}
          {/if}
        </div>
      </div>
    </div>
  </Fenetre>
{/snippet}

{#snippet exeat(p: PapierExeat)}
  <div class="impression" aria-hidden="true">
    <article class="papier papier-exeat">
      <header class="papier-tete">
        <div><strong class="papier-ecole">{p.ecole}</strong><span>{p.lieu ?? ""}</span><span>Année scolaire {p.annee}</span></div>
        <h2>Exeat</h2>
      </header>
      <p class="exeat-texte">{p.texte}</p>
      <dl class="exeat-lignes">
        {#each p.lignes as l (l.titre)}<dt>{l.titre}</dt><dd>{l.texte}</dd>{/each}
      </dl>
      <div class="exeat-code"><span>Code de l'exeat</span><strong>{p.code}</strong><p>{p.dossier}</p></div>
      <p class="papier-date">{p.fait_le}</p>
      <footer class="papier-pied exeat-pied"><span>Le parent ou tuteur</span><span></span><span>La direction (signature et cachet)</span></footer>
    </article>
  </div>
{/snippet}
