<script lang="ts">
  // « Classes et programme » (B32, D-091). Le moteur propose les noms, dit ce qui manque et ce
  // qui ne se change plus ; l'écran montre et renvoie ce qui est rempli.
  import { onMount, tick } from "svelte";
  import { moteur, phrase, sessionFinie as finie } from "../lib/moteur";
  import type { ClasseOuverte, DepuisRentree, EcranClasses, MatiereFeuille, Renvoi } from "../lib/types";
  import Refus from "../composants/Refus.svelte";
  import Fait from "../composants/Fait.svelte";
  import Fenetre from "../composants/Fenetre.svelte";
  import Onglets from "../composants/Onglets.svelte";
  import Jauge from "../composants/Jauge.svelte";
  import School from "@lucide/svelte/icons/school";
  import BookOpen from "@lucide/svelte/icons/book-open";
  import BookCopy from "@lucide/svelte/icons/book-copy";
  import CalendarRange from "@lucide/svelte/icons/calendar-range";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import ArrowRight from "@lucide/svelte/icons/arrow-right";
  import History from "@lucide/svelte/icons/history";
  import GraduationCap from "@lucide/svelte/icons/graduation-cap";
  import DoorOpen from "@lucide/svelte/icons/door-open";
  import UserCheck from "@lucide/svelte/icons/user-check";
  import PenLine from "@lucide/svelte/icons/pen-line";
  import Pencil from "@lucide/svelte/icons/pencil";
  import Trash2 from "@lucide/svelte/icons/trash-2";
  import Plus from "@lucide/svelte/icons/plus";
  import Lock from "@lucide/svelte/icons/lock";
  import Info from "@lucide/svelte/icons/info";
  import Check from "@lucide/svelte/icons/check";
  import X from "@lucide/svelte/icons/x";

  let {
    lire,
    ouvrir,
    visibles,
    sessionFinie,
    voulue = null,
  }: {
    lire: <T>(chemin: string, corps?: object) => Promise<T | null>;
    ouvrir: (code: string, inscription?: string, choisi?: string) => void;
    visibles: string[];
    sessionFinie: () => void;
    /** L'année et la rubrique où « Préparer l'année » envoie. */
    voulue?: DepuisRentree | null;
  } = $props();

  interface Vue {
    annee: string | null;
    onglet: string | null;
    niveau: string | null;
    serie: string | null;
  }

  let v = $state<EcranClasses | null>(null);
  let panneau = $state<"" | "ouvrir" | "modifier" | "retirer">("");
  let charge = $state(false);
  let envoi = $state(false);
  let refus = $state("");
  let lecture = 0;

  // Ouvrir des classes.
  let choixNiveau = $state(0);
  let noms = $state<string[]>([]);
  // Modifier une classe.
  let classe = $state<ClasseOuverte | null>(null);
  let nom = $state("");
  let salle = $state("");
  let titulaire = $state("");
  // La feuille du programme.
  let lignes = $state<MatiereFeuille[]>([]);
  let depuis = $state("");
  let modele = $state("");
  // Où l'on veut aller alors que la feuille n'est pas enregistrée.
  let cible = $state<Vue | null>(null);

  const f = $derived(v?.feuille ?? null);
  const aOuvrir = $derived(v?.ouvrir[choixNiveau]);
  const photo = (l: MatiereFeuille[]) => JSON.stringify(l.map((x) => [x.matiere, x.coefficient, x.heures, x.type_salle]));
  const change = $derived(!!f && photo(lignes) !== depuis);

  onMount(() => relire({ ...ici(), annee: voulue?.annee ?? null, onglet: voulue?.rubrique ?? null }));

  const ici = (): Vue => ({ annee: v?.annee ?? null, onglet: v?.onglet ?? null, niveau: f?.niveau ?? null, serie: f?.serie ?? null });

  function poser(e: EcranClasses) {
    v = e;
    lignes = e.feuille?.lignes.map((l) => ({ ...l })) ?? [];
    depuis = photo(lignes);
    modele = "";
    cible = null;
  }
  // Une réponse tardive ne remplace pas ce qui vient d'être fait (E-124).
  async function relire(vue: Vue = ici()) {
    const n = ++lecture;
    charge = true;
    const e = await lire<EcranClasses>("/bureau/classes", { vue });
    if (n !== lecture) return;
    charge = false;
    if (e) poser(e);
  }
  function fermer() {
    panneau = "";
    classe = null;
    refus = "";
  }
  async function aller(vue: Partial<Vue>, sansGarder = false) {
    const voulue = { ...ici(), ...vue };
    if (change && !sansGarder) {
      cible = voulue;
      await tick();
      document.querySelector(".prog-garder")?.scrollIntoView({ block: "nearest" });
      return;
    }
    fermer();
    relire(voulue);
  }
  async function montrer(p: typeof panneau) {
    panneau = p;
    refus = "";
    await tick();
    document.querySelector(".annee-panneau")?.scrollIntoView({ block: "nearest" });
  }
  function demanderOuverture() {
    fermer();
    prendre(0);
    montrer("ouvrir");
  }
  function prendre(i: number) {
    choixNiveau = i;
    noms = v?.ouvrir[i]?.noms.slice(0, 1) ?? [];
  }
  // Ce qui est déjà écrit reste ; on ajoute ou on enlève à la fin.
  function combien(n: number) {
    noms = Array.from({ length: n }, (_, i) => noms[i] ?? aOuvrir?.noms[i] ?? "");
  }
  function modifierClasse(c: ClasseOuverte) {
    fermer();
    classe = c;
    nom = c.nom;
    salle = v?.salles.some((s) => s.salle === c.salle) ? (c.salle ?? "") : "";
    titulaire = c.titulaire ?? "";
    montrer("modifier");
  }
  function partirDe(libelle: string) {
    const m = f?.modeles.find((x) => x.libelle === libelle);
    lignes = lignes.map((l) => {
      const x = m?.lignes.find((y) => y.matiere === l.matiere);
      return { ...l, coefficient: x?.coefficient ?? "", heures: x?.heures ?? "", type_salle: x?.type_salle ?? null };
    });
    // Ce qui est enseigné d'abord, comme sur une feuille déjà remplie.
    lignes = [...lignes.filter((l) => l.coefficient), ...lignes.filter((l) => !l.coefficient)];
  }

  async function agir(chemin: string, corps: object): Promise<boolean> {
    lecture++;
    charge = false;
    envoi = true;
    refus = "";
    try {
      const e = await moteur.appeler<EcranClasses>(chemin, { annee: v?.annee, ...corps });
      fermer();
      poser(e);
      window.scrollTo({ top: 0 });
      return true;
    } catch (err) {
      if (finie(err)) sessionFinie();
      else {
        refus = phrase(err);
        // Ce qui a changé entre-temps se montre sous le refus ; la saisie reste.
        if (v?.onglet === "classes") relire();
      }
      return false;
    } finally {
      envoi = false;
    }
  }
  const ouvrirClasses = () =>
    agir("/bureau/classes/ouvrir", { demande: { niveau: aOuvrir?.niveau, serie: aOuvrir?.serie, noms } });
  // La version suit l'écran relu après un refus : corriger puis renvoyer suffit.
  const versionLue = () =>
    v?.cycles.flatMap((c) => c.niveaux).flatMap((n) => n.classes).find((c) => c.classe === classe?.classe)?.version ?? classe?.version;
  const enregistrerClasse = () =>
    agir("/bureau/classes/modifier", {
      classe: classe?.classe,
      version: versionLue(),
      modification: { nom, salle: salle || null, titulaire: titulaire || null },
    });
  const retirerClasse = () => agir("/bureau/classes/retirer", { classe: classe?.classe, version: versionLue() });
  async function enregistrerFeuille() {
    const ensuite = cible;
    const fait = await agir("/bureau/classes/programme", {
      feuille: {
        niveau: f?.niveau,
        serie: f?.serie,
        lignes: lignes.map(({ matiere, coefficient, heures, type_salle, vu }) => ({ matiere, coefficient, heures, type_salle, vu })),
      },
    });
    if (fait && ensuite) {
      const dit = v?.fait ?? null;
      await relire(ensuite);
      if (v) v.fait = dit;
    }
  }
  function suivre(r: Renvoi) {
    ouvrir(r.ecran, undefined, r.ecran === "edt.construire" ? "enseignants" : undefined);
  }
</script>

{#snippet boutons(texte: string, bloque = false, danger = false)}
  {#if refus}<Refus message={refus} />{/if}
  <div class="panneau-actions">
    <button type="button" class="secondaire" disabled={envoi} onclick={fermer}><X size={16} /> Annuler</button>
    <button class={["principal", danger && "danger"]} disabled={envoi || bloque}><Check size={18} /> {envoi ? "…" : texte}</button>
  </div>
{/snippet}

{#if v}
  <header class="bandeau">
    <div>
      <h1>{v.titre}</h1>
      <p><School size={17} /><span>{v.resume}</span></p>
    </div>
    <div class="bandeau-actions">
      {#if v.annees.length}
        <label class="classes-annee">
          <CalendarRange size={17} />
          <select aria-label="Année" value={v.annee} disabled={envoi} onchange={(ev) => { const a = ev.currentTarget.value; ev.currentTarget.value = v?.annee ?? ""; aller({ annee: a, niveau: null, serie: null }); }}>
            {#each v.annees as a (a.annee)}<option value={a.annee}>{a.libelle}</option>{/each}
          </select>
        </label>
      {/if}
      {#if v.onglet === "classes" && !v.vide && v.ouvrir.length}<button class="principal bandeau-bouton" disabled={envoi} onclick={demanderOuverture}><Plus size={18} /> Ouvrir des classes</button>{/if}
    </div>
  </header>

  {#if v.fait}<Fait texte={v.fait} de={v} />{/if}
  {#if v.ferme}<p class="info"><Lock size={18} /><span>{v.ferme}</span></p>{/if}

  {#if v.vide}
    <div class="vide">
      <School size={34} />
      <p>{v.vide.phrase}</p>
      {#if visibles.includes(v.vide.ecran)}<button class="principal annee-ouvrir" onclick={() => v?.vide && suivre(v.vide)}>{v.vide.bouton} <ArrowRight size={18} /></button>{/if}
    </div>
  {/if}

  {#if v.onglets.length > 1}
    <Onglets onglets={v.onglets} icones={{ classes: School, programme: BookOpen }} titre="Classes ou programme" disabled={envoi} aller={(onglet) => aller({ onglet })} />
  {/if}

  <section class={["annee-corps", charge && "charge"]} inert={charge && !panneau}>
    {#if v.renvois.length}
      <ul class="annee-obstacles">
        {#each v.renvois as r (r.phrase)}
          <li>
            <TriangleAlert size={18} /><span>{r.phrase}</span>
            {#if r.bouton && visibles.includes(r.ecran)}<button type="button" class="secondaire" onclick={() => suivre(r)}>{r.bouton} <ArrowRight size={16} /></button>{/if}
          </li>
        {/each}
      </ul>
    {/if}

    {#if v.onglet === "classes" && !v.vide}
      {#if v.reprendre && panneau !== "ouvrir"}
        <div class="annee-bloc classes-reprendre">
          <History size={24} />
          <p>{v.reprendre.phrase}</p>
          <button class="principal" disabled={envoi} onclick={() => agir("/bureau/classes/reprendre", {})}>{envoi ? "…" : v.reprendre.bouton}</button>
        </div>
        {#if refus && !panneau}<Refus message={refus} />{/if}
      {/if}

      {#if panneau === "ouvrir" && aOuvrir}
        <Fenetre fermer={fermer}>
          <form class="formulaire cloture-confirmer annee-panneau" onsubmit={(ev) => { ev.preventDefault(); ouvrirClasses(); }}>
            <header class="entete">
              <span class="pastille-icone"><School size={24} /></span>
              <div><h1>Ouvrir des classes</h1><p>Une ou plusieurs classes du même niveau, d'un coup.</p></div>
            </header>
            <div class="corps">
              <div class="annee-champs">
                <span>
                  <label class="etiquette" for="classe-niveau">Niveau</label>
                  <span class="saisie">
                    <GraduationCap size={18} />
                    <select id="classe-niveau" value={choixNiveau} onchange={(ev) => prendre(Number(ev.currentTarget.value))}>
                      {#each v.ouvrir as n, i (n.libelle)}<option value={i}>{n.libelle}</option>{/each}
                    </select>
                  </span>
                </span>
                <span>
                  <span class="etiquette" id="classe-combien">Combien de classes ?</span>
                  <span class="annee-jours" role="group" aria-labelledby="classe-combien">
                    {#each aOuvrir.noms as _, i (i)}
                      <button type="button" class={["secondaire", noms.length === i + 1 && "choisie"]} aria-pressed={noms.length === i + 1} onclick={() => combien(i + 1)}>{i + 1}</button>
                    {/each}
                  </span>
                </span>
              </div>
              <div class="annee-champs">
                {#each noms as _, i (i)}
                  <span>
                    <label class="etiquette" for={`classe-nom-${i}`}>{noms.length > 1 ? `Nom de la classe ${i + 1}` : "Nom de la classe"}</label>
                    <span class="saisie"><PenLine size={18} /><input id={`classe-nom-${i}`} bind:value={noms[i]} /></span>
                  </span>
                {/each}
              </div>
              {@render boutons(noms.length > 1 ? `Ouvrir ces ${noms.length} classes` : "Ouvrir la classe", noms.some((n) => !n.trim()))}
            </div>
          </form>
        </Fenetre>
      {/if}

      {#each v.cycles as c (c.libelle)}
        <h2 class="annee-titre"><GraduationCap size={20} /> {c.libelle}</h2>
        {#each c.niveaux as n (n.libelle)}
          <article class="annee-bloc">
            <div class="classes-niveau"><h3>{n.libelle}</h3><span class="doux">{n.detail}</span></div>
            <ul class="classes-liste">
              {#each n.classes as k (k.classe)}
                <li>
                  {#if panneau === "modifier" && classe?.classe === k.classe}
                    <form class="annee-retirer annee-panneau" onsubmit={(ev) => { ev.preventDefault(); enregistrerClasse(); }}>
                      <div class="annee-champs">
                        <span>
                          <label class="etiquette" for="classe-nom">Nom</label>
                          <span class="saisie"><PenLine size={18} /><input id="classe-nom" bind:value={nom} /></span>
                        </span>
                        <span>
                          <label class="etiquette" for="classe-salle">Salle habituelle</label>
                          <span class="saisie">
                            <DoorOpen size={18} />
                            <select id="classe-salle" bind:value={salle}>
                              <option value="">Pas de salle fixe</option>
                              {#each v.salles as s (s.salle)}<option value={s.salle}>{s.libelle}</option>{/each}
                            </select>
                          </span>
                        </span>
                        <span>
                          <label class="etiquette" for="classe-titulaire">Titulaire</label>
                          <span class="saisie">
                            <UserCheck size={18} />
                            <select id="classe-titulaire" bind:value={titulaire} disabled={!!k.titulaire_fixe}>
                              <option value="">Pas encore choisi</option>
                              {#each v.titulaires as t (t.enseignant)}<option value={t.enseignant}>{t.libelle}</option>{/each}
                            </select>
                          </span>
                        </span>
                      </div>
                      {#if k.titulaire_fixe}<p class="info"><Info size={18} /><span>{k.titulaire_fixe}</span></p>{/if}
                      {@render boutons("Enregistrer", !nom.trim())}
                    </form>
                  {:else if panneau === "retirer" && classe?.classe === k.classe}
                    <form class="annee-retirer annee-panneau" onsubmit={(ev) => { ev.preventDefault(); retirerClasse(); }}>
                      <p>Retirer {k.nom} ? Elle n'a encore servi à rien ; elle peut se rouvrir ensuite.</p>
                      {@render boutons("Retirer", false, true)}
                    </form>
                  {:else}
                    <div class="classes-ligne">
                      <div>
                        <strong>{k.nom}</strong>
                        <span class="doux">{k.detail}</span>
                        {#if k.alerte}<span class="annee-alerte"><TriangleAlert size={15} /> {k.alerte}</span>{/if}
                      </div>
                      {#if k.places}<Jauge jauge={k.places} />{/if}
                      {#if v.peut_modifier}
                        <button class="lien" disabled={envoi} onclick={() => modifierClasse(k)} aria-label={`Modifier ${k.nom}`}><Pencil size={15} /> Modifier</button>
                        {#if k.peut_retirer}<button class="lien danger" disabled={envoi} onclick={() => { fermer(); classe = k; montrer("retirer"); }} aria-label={`Retirer ${k.nom}`}><Trash2 size={15} /> Retirer</button>{/if}
                      {/if}
                    </div>
                  {/if}
                </li>
              {/each}
            </ul>
          </article>
        {/each}
      {/each}
      {#if !v.cycles.length && !v.ouvrir.length}<div class="vide"><School size={34} /><p>Aucune classe cette année.</p></div>{/if}
    {/if}

    {#if f}
      <div class="annee-jours prog-niveaux" role="group" aria-label="Niveaux">
        {#each f.niveaux as n (n.niveau)}
          <button type="button" class={["prog-niveau", n.ton, n.actif && "actif"]} aria-pressed={n.actif} disabled={envoi} onclick={() => aller({ niveau: n.niveau, serie: null })}>
            <strong>{n.libelle}</strong><span>{n.detail}</span>
          </button>
        {/each}
      </div>

      <form class="formulaire prog-feuille" onsubmit={(ev) => { ev.preventDefault(); enregistrerFeuille(); }}>
        <header class="entete">
          <span class="pastille-icone"><BookOpen size={24} /></span>
          <div><h1>{f.titre}</h1><p>{f.resume}</p></div>
        </header>
        <div class="corps">
          {#if f.series.length}
            <div class="annee-jours" role="group" aria-label="Séries">
              {#each f.series as s (s.libelle)}
                <button type="button" class={["secondaire", s.actif && "choisie"]} aria-pressed={s.actif} disabled={envoi} onclick={() => aller({ serie: s.serie })}>{s.libelle}</button>
              {/each}
            </div>
          {/if}
          {#each f.a_savoir as p (p)}<p class="info"><Info size={18} /><span>{p}</span></p>{/each}
          {#if f.modeles.length && v.peut_modifier}
            <label class="prog-modele">
              <BookCopy size={18} /> Partir du programme de
              <select bind:value={modele} onchange={() => modele && partirDe(modele)}>
                <option value="">choisir un niveau</option>
                {#each f.modeles as m (m.libelle)}<option value={m.libelle}>{m.libelle}</option>{/each}
              </select>
            </label>
          {/if}

          <div class="prog-table" role="table" aria-label="Matières">
            <div class="prog-tete" role="row">
              <span role="columnheader">Matière</span><span role="columnheader">Coefficient</span><span role="columnheader">Heures par semaine</span><span role="columnheader">Salle</span>
            </div>
            {#each lignes as l (l.matiere)}
              <div class={["prog-ligne", !l.coefficient.trim() && "eteinte"]} role="row">
                <span role="cell">
                  <strong>{l.libelle}</strong>
                  {#if l.commun}<span class="doux">{l.commun}</span>{/if}
                  {#if l.enseignee}<span class="doux">{l.enseignee}</span>{/if}
                </span>
                <span role="cell"><input inputmode="decimal" bind:value={l.coefficient} placeholder="–" disabled={!v.peut_modifier} aria-label={`Coefficient de ${l.libelle}`} /></span>
                <span role="cell"><input inputmode="decimal" bind:value={l.heures} placeholder="–" disabled={!v.peut_modifier || !l.coefficient.trim()} aria-label={`Heures de ${l.libelle}`} /></span>
                <span role="cell">
                  <select bind:value={l.type_salle} disabled={!v.peut_modifier || !l.coefficient.trim()} aria-label={`Salle de ${l.libelle}`}>
                    <option value={null}>N'importe laquelle</option>
                    {#each f.types_salle as t (t.type_salle)}<option value={t.type_salle}>{t.libelle}</option>{/each}
                  </select>
                </span>
              </div>
            {/each}
          </div>
          {#if v.peut_modifier}<p class="doux prog-aide">Sans coefficient, la matière n'est pas enseignée à ce niveau.</p>{/if}

          {#if cible}
            <div class="annee-retirer prog-garder">
              <p>Ce programme a changé. L'enregistrer avant de le quitter ?</p>
              <div class="panneau-actions">
                <button type="button" class="secondaire" disabled={envoi} onclick={() => cible && aller(cible, true)}><X size={16} /> Ne pas garder</button>
                <button type="button" class="secondaire" disabled={envoi} onclick={() => (cible = null)}>Rester ici</button>
              </div>
            </div>
          {/if}
          {#if refus}<Refus message={refus} />{/if}
          {#if v.peut_modifier && change}
            <div class="panneau-actions prog-barre">
              <button type="button" class="secondaire" disabled={envoi} onclick={() => { refus = ""; relire(); }}><X size={16} /> Annuler les changements</button>
              <button class="principal" disabled={envoi || charge}><Check size={18} /> {envoi ? "…" : "Enregistrer le programme"}</button>
            </div>
          {/if}
        </div>
      </form>
    {/if}
  </section>
{/if}
