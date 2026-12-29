<script lang="ts">
  // « Absences des enseignants » (B24, D-083) : signaler une absence ou un retard, examiner le
  // motif, aller régler les cours ; l'enseignant n'y lit que les siennes. Le moteur réunit les
  // jours qui se suivent, compte les cours et rédige tout.
  import { onMount, tick } from "svelte";
  import { moteur, phrase, sessionFinie as finie } from "../lib/moteur";
  import type { EcranAbsencesEnseignants, GroupeAbsenceEnseignant, LigneAbsenceEnseignant, MomentAbsence, SignalerAbsence } from "../lib/types";
  import Refus from "../composants/Refus.svelte";
  import Fait from "../composants/Fait.svelte";
  import Fenetre from "../composants/Fenetre.svelte";
  import UserRoundX from "@lucide/svelte/icons/user-round-x";
  import UserRound from "@lucide/svelte/icons/user-round";
  import CalendarDays from "@lucide/svelte/icons/calendar-days";
  import CalendarClock from "@lucide/svelte/icons/calendar-clock";
  import FileClock from "@lucide/svelte/icons/file-clock";
  import ListChecks from "@lucide/svelte/icons/list-checks";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import CircleCheck from "@lucide/svelte/icons/circle-check";
  import Info from "@lucide/svelte/icons/info";
  import Clock from "@lucide/svelte/icons/clock";
  import Timer from "@lucide/svelte/icons/timer";
  import Paperclip from "@lucide/svelte/icons/paperclip";
  import PenLine from "@lucide/svelte/icons/pen-line";
  import BookOpen from "@lucide/svelte/icons/book-open";
  import Plus from "@lucide/svelte/icons/plus";
  import Search from "@lucide/svelte/icons/search";
  import SearchX from "@lucide/svelte/icons/search-x";
  import FilterX from "@lucide/svelte/icons/filter-x";
  import Check from "@lucide/svelte/icons/check";
  import Ban from "@lucide/svelte/icons/ban";
  import Trash from "@lucide/svelte/icons/trash-2";
  import X from "@lucide/svelte/icons/x";
  import ChevronLeft from "@lucide/svelte/icons/chevron-left";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";

  let {
    lire,
    sessionFinie,
    ouvrir,
    visibles,
  }: {
    lire: <T>(chemin: string, corps?: object) => Promise<T | null>;
    sessionFinie: () => void;
    ouvrir: (code: string, inscription?: string, choisi?: string, jour?: string) => void;
    visibles: string[];
  } = $props();

  type Quoi = "justifier" | "refuser" | "retirer";
  let v = $state<EcranAbsencesEnseignants | null>(null);
  let groupe = $state<GroupeAbsenceEnseignant | null>(null);
  let texte = $state("");
  let page = $state(1);
  let charge = $state(false);
  let refus = $state("");
  let envoi = $state(false);
  let note = $state(false);
  let panneau = $state<{ cle: string; quoi: Quoi } | null>(null);
  let enseignant = $state("");
  let retard = $state(false);
  let du = $state("");
  let plusieurs = $state(false);
  let au = $state("");
  let moment = $state<MomentAbsence>("journee");
  let minutes = $state<number | null>(null);
  let motif = $state("");
  let commentaire = $state("");
  let retour = $state("");
  let lecture = 0;
  let minuterie: ReturnType<typeof setTimeout> | undefined;

  const vue = () => ({ groupe, texte: texte.trim() || null, page });
  const cle = (l: LigneAbsenceEnseignant) => l.absences[0][0];
  const moments = $derived(v ? (retard ? v.moments.filter((m) => m.valeur !== "journee") : v.moments) : []);
  const pret = $derived(
    enseignant !== "" && du !== "" && (retard ? !!minutes && moment !== "journee" : !plusieurs || au !== ""),
  );

  onMount(relire);

  function poser(e: EcranAbsencesEnseignants) {
    v = e;
    page = e.page;
    groupe = e.cartes.find((c) => c.actif)?.groupe ?? null;
  }
  // Une réponse tardive ne ferme pas un panneau ouvert entre-temps (E-124).
  async function relire() {
    const n = ++lecture;
    charge = true;
    const e = await lire<EcranAbsencesEnseignants>("/bureau/absences_enseignants", { vue: vue() });
    if (n !== lecture) return;
    charge = false;
    if (e) poser(e);
  }
  function filtrer(g: GroupeAbsenceEnseignant) {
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
    // On cherche un enseignant dans toute l'année, pas seulement dans le groupe ouvert.
    groupe = "toutes";
    minuterie = setTimeout(relire, 250);
  }
  function effacer() {
    panneau = null;
    texte = "";
    page = 1;
    relire();
  }
  function aller(p: number) {
    panneau = null;
    page = p;
    relire();
  }
  async function noter() {
    refus = "";
    enseignant = motif = commentaire = au = "";
    du = v?.date_proposee ?? "";
    retard = plusieurs = false;
    moment = "journee";
    minutes = null;
    note = true;
    await tick();
    document.querySelector<HTMLElement>("#absent-qui")?.focus();
  }
  function choisirRetard(r: boolean) {
    retard = r;
    moment = r ? "matin" : "journee";
  }
  async function ouvrirPanneau(l: LigneAbsenceEnseignant, quoi: Quoi) {
    refus = "";
    motif = l.motif_code ?? "";
    commentaire = retour = "";
    panneau = { cle: cle(l), quoi };
    await tick();
    document.querySelector<HTMLElement>(quoi === "justifier" ? "#motif-decide" : quoi === "refuser" ? "#note-decide" : ".absent-panneau .principal")?.focus();
  }

  async function agir(chemin: string, corps: object): Promise<boolean> {
    envoi = true;
    refus = "";
    lecture++;
    charge = false;
    try {
      poser(await moteur.appeler<EcranAbsencesEnseignants>(chemin, { vue: vue(), ...corps }));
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
  async function enregistrer() {
    const demande: SignalerAbsence = {
      enseignant,
      type: retard ? "retard" : "absence",
      du,
      au: !retard && plusieurs ? au : null,
      moment,
      minutes: retard ? minutes : null,
      motif: motif || null,
      commentaire: commentaire.trim() || null,
    };
    // Ce qui vient d'être noté doit se voir : la recherche ne le cache pas.
    texte = "";
    page = 1;
    if (await agir("/bureau/absences_enseignants/signaler", { demande })) note = false;
  }
  function decider(l: LigneAbsenceEnseignant, quoi: Quoi) {
    if (quoi === "retirer") return agir("/bureau/absences_enseignants/retirer", { absences: l.absences, des: retour || null });
    return agir("/bureau/absences_enseignants/trancher", {
      demande: {
        absences: l.absences,
        accepte: quoi === "justifier",
        motif: quoi === "justifier" ? motif || null : null,
        commentaire: commentaire.trim() || null,
      },
    });
  }
</script>

{#if v}
  <header class="bandeau">
    <div>
      <h1>{v.titre}</h1>
      <p><UserRoundX size={17} /><span>{v.resume}</span></p>
    </div>
    {#if v.direction && !v.bloque}
      <button class="principal bandeau-bouton" onclick={noter}><Plus size={18} /> Signaler une absence</button>
    {/if}
  </header>

  {#if v.bloque}
    <div class="vide"><Info size={34} /><p>{v.bloque}</p></div>
  {:else}
    {#if v.cartes.length}
      <ul class="cartes-filtre cartes-suivi" aria-label="Filtres">
        {#each v.cartes as c, i (c.groupe)}
          <li>
            <button class={["carte-filtre", c.ton, c.actif && "actif"]} aria-pressed={c.actif} onclick={() => filtrer(c.groupe)}>
              <span class="carte-filtre-tete">
                {#if i === 0}<UserRoundX size={17} />{:else if i === 1}<FileClock size={17} />{:else if i === 2}<CalendarClock size={17} />{:else}<ListChecks size={17} />{/if}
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
    {#if v.a_savoir && !note}
      <div class="indispo-savoir absent-savoir">
        <TriangleAlert size={18} />
        <span>{v.a_savoir}</span>
        {#if v.a_savoir_le && visibles.includes("edt.changements")}
          <button class="secondaire" onclick={() => ouvrir("edt.changements", undefined, undefined, v!.a_savoir_le!)}><CalendarClock size={16} /> Voir ces cours</button>
        {/if}
      </div>
    {/if}
    {#if refus && !note && !panneau}<Refus message={refus} />{/if}

    {#if note}{@render formulaire()}{/if}

    <section class={["feuille liste-suivi", charge && "charge"]}>
      {#if v.direction}
        <div class="outils">
          <label class="saisie outil-recherche">
            <Search size={18} />
            <input bind:value={texte} oninput={chercher} placeholder="Chercher un enseignant" autocomplete="off" aria-label="Chercher" />
          </label>
          {#if v.filtre}<button class="lien effacer" onclick={effacer}><FilterX size={16} /> Effacer</button>{/if}
        </div>
      {/if}
      {#if v.bilan}<p class="absent-bilan"><Info size={16} /> {v.bilan}</p>{/if}

      {#if v.vide}
        <div class="vide-liste">
          {#if v.filtre}<SearchX size={34} />{:else}<CircleCheck size={34} />{/if}
          <p>{v.vide}</p>
          {#if v.filtre}<button class="secondaire" onclick={effacer}>Effacer la recherche</button>{/if}
        </div>
      {:else}
        <ul class="absent-lignes" aria-label="Absences">
          {#each v.lignes as l (cle(l))}
            <li class="absent-ligne">
              <div class="absent-tete">
                <span class="ev-texte">
                  {#if v.direction}<strong>{l.nom}</strong>{/if}
                  <span class="absent-quand"><CalendarDays size={15} /> {l.quand}</span>
                  {#if l.quoi || l.motif || l.commentaire}<span class="doux absent-quoi">{#if l.quoi}<span><Timer size={14} /> {l.quoi}</span>{/if}{#if l.motif}<span><Paperclip size={14} /> {l.motif}</span>{/if}{#if l.commentaire}<span><PenLine size={14} /> {l.commentaire}</span>{/if}</span>{/if}
                  {#if l.cours}
                    <span class={["absent-cours", l.a_regler_le && "a-regler"]}>
                      {#if l.a_regler_le}<TriangleAlert size={15} />{:else}<BookOpen size={15} />{/if} {l.cours}
                    </span>
                  {/if}
                </span>
                <span class={["pastille", l.ton]}>{l.etat}</span>
              </div>
              {#if v.direction && panneau?.cle !== cle(l)}
                <div class="absent-actions">
                  {#if l.a_regler_le && visibles.includes("edt.changements")}
                    <button class="principal" onclick={() => ouvrir("edt.changements", undefined, undefined, l.a_regler_le!)}><CalendarClock size={16} /> Régler les cours</button>
                  {/if}
                  {#if l.peut_justifier}<button class="secondaire" onclick={() => ouvrirPanneau(l, "justifier")}><Check size={16} /> Justifier</button>{/if}
                  {#if l.peut_refuser}<button class="secondaire" onclick={() => ouvrirPanneau(l, "refuser")}><Ban size={16} /> Refuser</button>{/if}
                  <button class="lien danger" onclick={() => ouvrirPanneau(l, "retirer")}><Trash size={15} /> Retirer</button>
                </div>
              {:else if v.direction && panneau}
                {@render decision(l, panneau.quoi)}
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

{#snippet decision(l: LigneAbsenceEnseignant, quoi: Quoi)}
  <form
    class="panneau-suivi absent-panneau"
    onsubmit={(e) => {
      e.preventDefault();
      decider(l, quoi);
    }}
  >
    {#if quoi === "retirer"}
      <h3>Notée par erreur ? Elle disparaît de la liste.</h3>
      {#if l.du !== l.au}
        <span>
          <label for="retour">Revenu plus tôt ? Jour du retour <span class="doux">facultatif</span></label>
          <input id="retour" type="date" min={l.du} max={l.au} bind:value={retour} />
        </span>
      {/if}
    {:else}
      <div class={[quoi === "justifier" && "suivi-champs"]}>
      {#if quoi === "justifier"}
        <span>
          <label for="motif-decide">Motif</label>
          <select id="motif-decide" bind:value={motif}>
            <option value="" disabled>Choisir…</option>
            {#each v!.motifs as m (m.valeur)}<option value={m.valeur}>{m.libelle}</option>{/each}
          </select>
        </span>
      {/if}
      <span>
        <label for="note-decide">Commentaire <span class="doux">facultatif</span></label>
        <input id="note-decide" bind:value={commentaire} autocomplete="off" />
      </span>
      </div>
    {/if}
    {#if refus}<Refus message={refus} />{/if}
    <div class="panneau-actions">
      <button type="button" class="secondaire" onclick={() => { panneau = null; refus = ""; }}><X size={16} /> Annuler</button>
      <button class={["principal", quoi === "retirer" && "danger"]} disabled={envoi || (quoi === "justifier" && motif === "")}>
        {#if quoi === "justifier"}<Check size={16} /> Justifier{:else if quoi === "refuser"}<Ban size={16} /> Refuser le motif{:else}<Trash size={16} /> {retour ? "Retirer dès ce jour" : "Oui, retirer"}{/if}
      </button>
    </div>
  </form>
{/snippet}

{#snippet formulaire()}
  <Fenetre fermer={() => { note = false; refus = ""; }}>
    <form
      class="formulaire incident-form indispo-form"
      onsubmit={(e) => {
        e.preventDefault();
        if (pret) enregistrer();
      }}
    >
      <header class="entete">
        <span class="pastille-icone"><UserRoundX size={24} /></span>
        <div>
          <h1>Signaler une absence</h1>
          <p>Les cours à remplacer vous sont montrés juste après.</p>
        </div>
      </header>
      <div class="corps incident-corps">
        <label class="etiquette" for="absent-qui">Enseignant</label>
        <span class="saisie">
          <UserRound size={18} />
          <select id="absent-qui" bind:value={enseignant}>
            <option value="" disabled>Choisir</option>
            {#each v!.enseignants as t (t.valeur)}<option value={t.valeur}>{t.libelle}</option>{/each}
          </select>
        </span>

        <div class="ecrire-publics segments" role="group" aria-label="Absence ou retard">
          <button type="button" class={["ecrire-public", !retard && "actif"]} aria-pressed={!retard} onclick={() => choisirRetard(false)}>Absence</button>
          <button type="button" class={["ecrire-public", retard && "actif"]} aria-pressed={retard} onclick={() => choisirRetard(true)}>Retard</button>
        </div>

        <div class="deux">
          <span>
            <label class="etiquette" for="absent-du">{plusieurs && !retard ? "Du" : "Jour"}</label>
            <span class="saisie"><CalendarDays size={18} /><input id="absent-du" type="date" bind:value={du} /></span>
          </span>
          {#if retard}
            <span>
              <label class="etiquette" for="absent-minutes">Minutes de retard</label>
              <span class="saisie"><Timer size={18} /><input id="absent-minutes" type="number" min="1" max="600" bind:value={minutes} /></span>
            </span>
          {:else if plusieurs}
            <span>
              <label class="etiquette" for="absent-au">Au</label>
              <span class="saisie"><CalendarDays size={18} /><input id="absent-au" type="date" min={du} bind:value={au} /></span>
            </span>
          {:else}
            <span class="absent-plus"><button type="button" class="lien" onclick={() => (plusieurs = true)}><Plus size={16} /> Plusieurs jours</button></span>
          {/if}
        </div>

        <span class="incident-etiquette"><Clock size={16} /> À quel moment ?</span>
        <div class="ecrire-publics segments" role="group" aria-label="Moment">
          {#each moments as m (m.valeur)}
            <button type="button" class={["ecrire-public", moment === m.valeur && "actif"]} aria-pressed={moment === m.valeur} onclick={() => (moment = m.valeur)}>{m.libelle}</button>
          {/each}
        </div>

        <div class="deux">
          <span>
            <label class="etiquette" for="absent-motif">Motif <span class="facultatif">facultatif</span></label>
            <span class="saisie">
              <Paperclip size={18} />
              <select id="absent-motif" bind:value={motif}>
                <option value="">Pas encore connu</option>
                {#each v!.motifs as m (m.valeur)}<option value={m.valeur}>{m.libelle}</option>{/each}
              </select>
            </span>
          </span>
          <span>
            <label class="etiquette" for="absent-note">Commentaire <span class="facultatif">facultatif</span></label>
            <span class="saisie"><PenLine size={18} /><input id="absent-note" bind:value={commentaire} autocomplete="off" /></span>
          </span>
        </div>

        {#if refus}<Refus message={refus} />{/if}
        <div class="panneau-actions">
          <button type="button" class="secondaire" disabled={envoi} onclick={() => { note = false; refus = ""; }}><X size={16} /> Annuler</button>
          <button class="principal" disabled={!pret || envoi}>{envoi ? "…" : "Enregistrer"}</button>
        </div>
      </div>
    </form>
  </Fenetre>
{/snippet}
