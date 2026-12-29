<script lang="ts">
  // « Frais et tarifs » (B39, D-098). Le moteur propose les dates, vérifie que leur somme fait le
  // montant et dit ce que chaque réglage change ; l'écran montre et renvoie ce qui est rempli.
  import { onMount, tick } from "svelte";
  import { moteur, phrase, sessionFinie as finie } from "../lib/moteur";
  import type { ConsequenceImpaye, DateProposee, EcranTarifs, FraisDeclare, ModeleDates, PourQui, ReductionDeclaree, RegleImpaye, TarifDeclare } from "../lib/types";
  import Refus from "../composants/Refus.svelte";
  import Tags from "@lucide/svelte/icons/tags";
  import Percent from "@lucide/svelte/icons/percent";
  import CreditCard from "@lucide/svelte/icons/credit-card";
  import BellRing from "@lucide/svelte/icons/bell-ring";
  import CalendarRange from "@lucide/svelte/icons/calendar-range";
  import CalendarClock from "@lucide/svelte/icons/calendar-clock";
  import CircleCheck from "@lucide/svelte/icons/circle-check";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import ArrowRight from "@lucide/svelte/icons/arrow-right";
  import Banknote from "@lucide/svelte/icons/banknote";
  import PenLine from "@lucide/svelte/icons/pen-line";
  import Pencil from "@lucide/svelte/icons/pencil";
  import Trash2 from "@lucide/svelte/icons/trash-2";
  import Undo2 from "@lucide/svelte/icons/undo-2";
  import Users from "@lucide/svelte/icons/users";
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
  }: {
    lire: <T>(chemin: string, corps?: object) => Promise<T | null>;
    ouvrir: (code: string, inscription?: string, choisi?: string) => void;
    visibles: string[];
    sessionFinie: () => void;
  } = $props();

  type Quoi = "" | "frais" | "retirer-frais" | "montant" | "retirer-montant" | "reduction" | "retirer-reduction" | "regle" | "retirer-regle";

  let v = $state<EcranTarifs | null>(null);
  let panneau = $state<Quoi>("");
  let charge = $state(false);
  let envoi = $state(false);
  let refus = $state("");
  let lecture = 0;

  let frais = $state<FraisDeclare | null>(null);
  let tarif = $state<TarifDeclare | null>(null);
  let reduction = $state<ReductionDeclaree | null>(null);
  let regle = $state<RegleImpaye | null>(null);
  // Un frais, une réduction.
  let nom = $state("");
  let genre = $state("");
  let obligatoire = $state(true);
  // Un montant : pour qui, combien, quand.
  let pour = $state<PourQui[]>([]);
  let montant = $state("");
  let dates = $state<{ libelle: string; date_limite: string; montant: string }[]>([]);
  let modele = $state("");
  // Une réduction : sa manière et sa valeur.
  let mode = $state<"pourcentage" | "montant">("pourcentage");
  let valeur = $state("");
  // Une règle.
  let consequence = $state<ConsequenceImpaye>("alerte");
  let surFrais = $state("");
  let jours = $state("");
  let minimum = $state("");
  let acceptes = $state<string[]>([]);

  const chiffres = (t: string) => t.replace(/\s/g, "");
  const entier = (t: string) => /^\d+$/.test(chiffres(t));
  const lisible = (n: number) => n.toLocaleString("fr-FR");
  const modesChanges = $derived(!!v && v.modes.some((m) => m.accepte !== acceptes.includes(m.code)));

  onMount(() => relire());

  function poser(e: EcranTarifs) {
    v = e;
    acceptes = e.modes.filter((m) => m.accepte).map((m) => m.code);
  }
  // Une réponse tardive ne remplace pas ce qui vient d'être fait (E-124).
  async function relire(vue: object = { annee: v?.annee ?? null, onglet: v?.onglet ?? null }) {
    const n = ++lecture;
    charge = true;
    const e = await lire<EcranTarifs>("/bureau/tarifs", { vue });
    if (n !== lecture) return;
    charge = false;
    if (e) poser(e);
  }
  function fermer() {
    panneau = "";
    frais = tarif = reduction = regle = null;
    refus = "";
  }
  async function montrer(p: Quoi) {
    panneau = p;
    refus = "";
    await tick();
    document.querySelector(".annee-panneau")?.scrollIntoView({ block: "nearest" });
  }
  function aller(vue: { annee?: string; onglet?: string }) {
    fermer();
    relire({ annee: v?.annee ?? null, onglet: v?.onglet ?? null, ...vue });
  }

  // --- Ouvrir un formulaire ---
  function ouvrirFrais(f: FraisDeclare | null) {
    fermer();
    frais = f;
    nom = f?.libelle ?? "";
    genre = f?.categorie ?? "";
    obligatoire = f?.obligatoire ?? true;
    montrer("frais");
  }
  function choisirGenre(c: string) {
    const avant = v?.genres.find((g) => g.categorie === genre);
    const g = v?.genres.find((x) => x.categorie === c);
    genre = c;
    refus = "";
    if (!g) return;
    // Le nom que la personne a tapé reste ; un nom proposé suit le choix.
    if (!nom.trim() || nom === avant?.nom) nom = g.nom;
    if (!frais) obligatoire = g.obligatoire;
  }
  function ouvrirMontant(f: FraisDeclare, t: TarifDeclare | null) {
    fermer();
    frais = f;
    tarif = t;
    pour = t ? [{ cycle: t.cycle, niveau: t.niveau }] : f.tarifs.length || !f.libres.length ? [] : [{ cycle: null, niveau: null }];
    montant = t ? lisible(t.valeur) : "";
    dates = (t?.echeances ?? []).map((x) => ({ libelle: x.libelle, date_limite: x.date_limite, montant: lisible(x.montant) }));
    modele = t && !t.echeances.length ? "Sans date" : "";
    montrer("montant");
  }
  const memePour = (a: PourQui, b: PourQui) => a.cycle === b.cycle && a.niveau === b.niveau;
  const estPris = (p: PourQui) => pour.some((x) => memePour(x, p));
  const estEcole = (p: PourQui) => !p.cycle && !p.niveau;
  function basculer(p: PourQui) {
    const un = { cycle: p.cycle, niveau: p.niveau };
    if (pour.some((x) => memePour(x, un))) pour = pour.filter((x) => !memePour(x, un));
    else pour = estEcole(un) ? [un] : [...pour.filter((x) => !estEcole(x)), un];
  }
  function ouvrirReduction(r: ReductionDeclaree | null) {
    fermer();
    reduction = r;
    nom = r?.libelle ?? "";
    mode = r?.mode ?? "pourcentage";
    valeur = r?.valeur ? lisible(r.valeur) : "";
    montrer("reduction");
  }
  function ouvrirRegle(r: RegleImpaye | null) {
    fermer();
    regle = r;
    consequence = r?.consequence ?? "alerte";
    surFrais = "";
    jours = String(r?.jours ?? 15);
    minimum = r?.minimum ? lisible(r.minimum) : "";
    montrer("regle");
  }

  // --- Les dates proposées : le moteur répartit, l'école ajuste ---
  let demande = 0;
  async function proposer(partir: object) {
    const n = ++demande;
    refus = "";
    try {
      const d = await moteur.appeler<DateProposee[]>("/bureau/tarifs/dates", {
        annee: v?.annee,
        pour: pour[0] ?? { cycle: null, niveau: null },
        montant: Number(chiffres(montant)),
        partir,
      });
      if (n === demande) dates = d.map((x) => ({ libelle: x.libelle, date_limite: x.date_limite, montant: lisible(x.montant) }));
    } catch (err) {
      if (finie(err)) sessionFinie();
      else if (n === demande) refus = phrase(err);
    }
  }
  function choisirModele(m: ModeleDates) {
    modele = m.libelle;
    if (m.modele) proposer({ modele: m.modele });
    else {
      demande++;
      dates = [];
    }
  }
  const envoyees = () => dates.map((d) => ({ libelle: d.libelle, date_limite: d.date_limite, montant: Number(chiffres(d.montant)) }));
  function montantChange() {
    if (!entier(montant)) return;
    montant = lisible(Number(chiffres(montant)));
    if (!dates.length || !dates.every((d) => d.date_limite && entier(d.montant))) return;
    if (envoyees().reduce((t, d) => t + d.montant, 0) !== Number(chiffres(montant))) proposer({ dates: envoyees() });
  }
  const montantBloque = $derived(!entier(montant) || !pour.length || (!dates.length && modele !== "Sans date") || dates.some((d) => !d.date_limite || !d.libelle.trim() || !entier(d.montant)));

  async function agir(chemin: string, corps: object) {
    lecture++;
    charge = false;
    envoi = true;
    refus = "";
    try {
      const e = await moteur.appeler<EcranTarifs>(chemin, { annee: v?.annee ?? null, ...corps });
      fermer();
      poser(e);
      window.scrollTo({ top: 0 });
    } catch (err) {
      if (finie(err)) sessionFinie();
      else {
        refus = phrase(err);
        // Ce qui a changé entre-temps se montre sous le refus ; la saisie reste.
        if (v?.onglet !== "modes") relire();
      }
    } finally {
      envoi = false;
    }
  }
  // La version suit l'écran relu après un refus : corriger puis renvoyer suffit.
  const fraisLu = () => v?.frais.find((f) => f.frais === frais?.frais)?.version ?? frais?.version;
  const tarifLu = () => v?.frais.flatMap((f) => f.tarifs).find((t) => t.tarif === tarif?.tarif)?.version ?? tarif?.version;
  const reductionLue = () => v?.reductions.find((r) => r.reduction === reduction?.reduction)?.version ?? reduction?.version;
  const regleLue = () => v?.regles.find((r) => r.regle === regle?.regle)?.version ?? regle?.version;

  const enregistrerFrais = () =>
    agir("/bureau/tarifs/frais", {
      frais: frais?.frais ?? null,
      version: frais ? fraisLu() : null,
      fiche: { libelle: nom, categorie: genre, obligatoire },
    });
  function enregistrerMontant() {
    const m = { montant: Number(chiffres(montant)), echeances: envoyees() };
    if (tarif) agir("/bureau/tarifs/changer", { tarif: tarif.tarif, version: tarifLu(), montant: m });
    else agir("/bureau/tarifs/poser", { frais: frais?.frais, pour, montant: m });
  }
  const enregistrerReduction = () =>
    agir("/bureau/tarifs/reduction", {
      reduction: reduction?.reduction ?? null,
      version: reduction ? reductionLue() : null,
      fiche: { libelle: nom, mode, valeur: valeur.trim() ? Number(chiffres(valeur)) : null },
    });
  function enregistrerRegle() {
    const fiche = { jours: Number(chiffres(jours)), minimum: minimum.trim() ? Number(chiffres(minimum)) : null };
    if (regle) agir("/bureau/tarifs/changer_regle", { regle: regle.regle, version: regleLue(), fiche });
    else agir("/bureau/tarifs/regle", { consequence, frais: surFrais || null, fiche });
  }
</script>

{#snippet boutons(texte: string, bloque = false)}
  {#if refus}<Refus message={refus} />{/if}
  <div class="panneau-actions">
    <button type="button" class="secondaire" disabled={envoi} onclick={fermer}><X size={16} /> Annuler</button>
    <button class="principal" disabled={envoi || bloque}><Check size={18} /> {envoi ? "…" : texte}</button>
  </div>
{/snippet}

{#snippet formFrais()}
  <form class="formulaire cloture-confirmer annee-panneau" onsubmit={(ev) => { ev.preventDefault(); enregistrerFrais(); }}>
    <header class="entete">
      <span class="pastille-icone"><Tags size={24} /></span>
      <div><h1>{frais ? `Modifier ${frais.libelle}` : "Ajouter un frais"}</h1><p>{frais ? "Ce que les élèves doivent déjà ne change pas." : "Le montant se fixe juste après."}</p></div>
    </header>
    <div class="corps">
      <div>
        <span class="etiquette" id="frais-genre">Quel frais ?</span>
        <div class="annee-jours" role="group" aria-labelledby="frais-genre">
          {#each v?.genres ?? [] as g (g.categorie)}
            <button type="button" class={["secondaire", genre === g.categorie && "choisie"]} aria-pressed={genre === g.categorie} onclick={() => choisirGenre(g.categorie)}>{g.libelle}</button>
          {/each}
        </div>
      </div>
      <div>
        <label class="etiquette" for="frais-nom">Son nom</label>
        <span class="saisie"><PenLine size={18} /><input id="frais-nom" bind:value={nom} placeholder="Par exemple : tenue de sport" autocomplete="off" /></span>
      </div>
      <div class="annee-modes" role="group" aria-label="À qui le demander">
        <button type="button" class={["annee-mode", obligatoire && "choisie"]} aria-pressed={obligatoire} onclick={() => (obligatoire = true)}><strong>Demandé à tous</strong>Ajouté tout seul à chaque élève inscrit.</button>
        <button type="button" class={["annee-mode", !obligatoire && "choisie"]} aria-pressed={!obligatoire} onclick={() => (obligatoire = false)}><strong>Sur demande</strong>Ajouté à l'élève qui le prend, comme la cantine.</button>
      </div>
      {@render boutons(frais ? "Enregistrer" : "Ajouter ce frais", !nom.trim() || !genre)}
    </div>
  </form>
{/snippet}

{#snippet formMontant()}
  <form class="annee-retirer annee-panneau tarif-form" onsubmit={(ev) => { ev.preventDefault(); enregistrerMontant(); }}>
    {#if tarif}
      <p><strong>{tarif.pour}</strong></p>
      {#if tarif.deja}<p class="info"><Info size={18} /><span>{tarif.deja}</span></p>{/if}
    {:else}
      <div>
        <span class="etiquette" id="tarif-pour">Pour qui ? <span class="doux">(plusieurs choix possibles)</span></span>
        <div class="annee-jours tarif-pour" role="group" aria-labelledby="tarif-pour">
          {#each frais?.libres ?? [] as p (p.libelle + p.cycle + p.niveau)}
            <button type="button" class={["secondaire", estPris(p) && "choisie", !p.niveau && "large"]} aria-pressed={estPris(p)} onclick={() => basculer(p)}>{p.libelle}</button>
          {/each}
        </div>
      </div>
    {/if}
    <div class="tarif-montant">
      <label class="etiquette" for="tarif-montant">Montant pour l'année</label>
      <span class="saisie"><Banknote size={18} /><input id="tarif-montant" inputmode="numeric" bind:value={montant} onchange={montantChange} autocomplete="off" /><span class="doux">GNF</span></span>
    </div>
    <div>
      <span class="etiquette" id="tarif-quand">À payer quand ?</span>
      <div class="annee-jours" role="group" aria-labelledby="tarif-quand">
        {#each v?.modeles ?? [] as m (m.libelle)}
          <button type="button" class={["secondaire", modele === m.libelle && "choisie"]} aria-pressed={modele === m.libelle} disabled={!!m.modele && !entier(montant)} onclick={() => choisirModele(m)}>{m.libelle}</button>
        {/each}
      </div>
    </div>
    {#if dates.length}
      <div class="tarif-dates">
        {#each dates as d, i (i)}
          <div class="ligne-echeance">
            <input bind:value={d.libelle} aria-label={`Nom de la date ${i + 1}`} />
            <input type="date" bind:value={d.date_limite} aria-label={`Avant le, date ${i + 1}`} />
            <input inputmode="numeric" bind:value={d.montant} aria-label={`Montant de la date ${i + 1}`} />
            <button type="button" class="lien" aria-label={`Retirer la date ${i + 1}`} onclick={() => (dates = dates.filter((_, j) => j !== i))}><Trash2 size={16} /></button>
          </div>
        {/each}
        <button type="button" class="lien" onclick={() => (dates = [...dates, { libelle: "", date_limite: "", montant: "" }])}><Plus size={16} /> Ajouter une date</button>
      </div>
    {:else if modele === "Sans date"}
      <p class="doux">À payer avant la fin de l'année : aucun retard n'est signalé d'ici là.</p>
    {/if}
    {@render boutons("Enregistrer le montant", montantBloque)}
  </form>
{/snippet}

{#snippet formReduction()}
  <form class="formulaire cloture-confirmer annee-panneau" onsubmit={(ev) => { ev.preventDefault(); enregistrerReduction(); }}>
    <header class="entete">
      <span class="pastille-icone"><Percent size={24} /></span>
      <div><h1>{reduction ? `Modifier ${reduction.libelle}` : "Ajouter une réduction"}</h1><p>{reduction ? "Celles déjà accordées ne changent pas." : "Elle s'accorde ensuite élève par élève, jamais toute seule."}</p></div>
    </header>
    <div class="corps">
      <div class="annee-champs">
        <span>
          <label class="etiquette" for="reduction-nom">Son nom</label>
          <span class="saisie"><PenLine size={18} /><input id="reduction-nom" bind:value={nom} placeholder="Par exemple : enfant du personnel" autocomplete="off" /></span>
        </span>
        <span>
          <span class="etiquette" id="reduction-mode">En moins</span>
          <span class="annee-jours" role="group" aria-labelledby="reduction-mode">
            <button type="button" class={["secondaire", mode === "pourcentage" && "choisie"]} aria-pressed={mode === "pourcentage"} onclick={() => (mode = "pourcentage")}>Un pourcentage</button>
            <button type="button" class={["secondaire", mode === "montant" && "choisie"]} aria-pressed={mode === "montant"} onclick={() => (mode = "montant")}>Une somme</button>
          </span>
        </span>
        <span>
          <label class="etiquette" for="reduction-valeur">Combien <span class="doux">(facultatif)</span></label>
          <span class="saisie"><Percent size={18} /><input id="reduction-valeur" inputmode="numeric" bind:value={valeur} placeholder="Décidé pour chaque élève" autocomplete="off" /><span class="doux">{mode === "montant" ? "GNF" : "%"}</span></span>
        </span>
      </div>
      {@render boutons(reduction ? "Enregistrer" : "Ajouter cette réduction", !nom.trim() || (!!valeur.trim() && !entier(valeur)))}
    </div>
  </form>
{/snippet}

{#snippet formRegle()}
  <form class="formulaire cloture-confirmer annee-panneau" onsubmit={(ev) => { ev.preventDefault(); enregistrerRegle(); }}>
    <header class="entete">
      <span class="pastille-icone"><BellRing size={24} /></span>
      <div><h1>{regle ? regle.titre : "Ajouter une règle"}</h1><p>{regle ? regle.detail : "Ce qui arrive quand une date de paiement est dépassée."}</p></div>
    </header>
    <div class="corps">
      {#if !regle}
        <div class="annee-modes" role="group" aria-label="Ce qui arrive">
          {#each v?.consequences ?? [] as c (c.consequence)}
            <button type="button" class={["annee-mode", consequence === c.consequence && "choisie"]} aria-pressed={consequence === c.consequence} onclick={() => (consequence = c.consequence)}><strong>{c.titre}</strong>{c.aide}</button>
          {/each}
        </div>
      {/if}
      <div class="annee-champs">
        <span>
          <label class="etiquette" for="regle-jours">Après combien de jours de retard ?</label>
          <span class="saisie"><CalendarClock size={18} /><input id="regle-jours" inputmode="numeric" bind:value={jours} autocomplete="off" /><span class="doux">jours</span></span>
        </span>
        {#if !regle}
          <span>
            <label class="etiquette" for="regle-frais">Pour quel frais ?</label>
            <span class="saisie"><Tags size={18} />
              <select id="regle-frais" bind:value={surFrais}>
                <option value="">Tous les frais</option>
                {#each v?.frais ?? [] as f (f.frais)}<option value={f.frais}>{f.libelle}</option>{/each}
              </select>
            </span>
          </span>
        {/if}
        <span>
          <label class="etiquette" for="regle-minimum">À partir de <span class="doux">(facultatif)</span></label>
          <span class="saisie"><Banknote size={18} /><input id="regle-minimum" inputmode="numeric" bind:value={minimum} placeholder="N'importe quelle somme" autocomplete="off" /><span class="doux">GNF</span></span>
        </span>
      </div>
      {@render boutons(regle ? "Enregistrer" : "Ajouter cette règle", !entier(jours) || (!!minimum.trim() && !entier(minimum)))}
    </div>
  </form>
{/snippet}

{#if v}
  <header class="bandeau">
    <div>
      <h1>{v.titre}</h1>
      <p><Tags size={17} /><span>{v.resume}</span></p>
    </div>
    {#if v.annees.length}
      <label class="classes-annee">
        <CalendarRange size={17} />
        <select aria-label="Année" value={v.annee} disabled={envoi} onchange={(ev) => aller({ annee: ev.currentTarget.value })}>
          {#each v.annees as a (a.annee)}<option value={a.annee}>{a.libelle}</option>{/each}
        </select>
      </label>
    {/if}
  </header>

  {#if v.fait}<p class="bandeau-fait"><CircleCheck size={18} /> {v.fait}</p>{/if}
  {#if v.ferme && (v.onglet === "frais" || v.onglet === "impayes")}<p class="info"><Lock size={18} /><span>{v.ferme}</span></p>{/if}

  <ul class="cartes-filtre classes-onglets" aria-label="Que régler ?">
    {#each v.onglets as o (o.onglet)}
      <li>
        <button class={["carte-filtre", o.ton, o.actif && "actif"]} aria-pressed={o.actif} disabled={envoi} onclick={() => aller({ onglet: o.onglet })}>
          <span class="carte-filtre-tete">{#if o.onglet === "frais"}<Tags size={17} />{:else if o.onglet === "reductions"}<Percent size={17} />{:else if o.onglet === "modes"}<CreditCard size={17} />{:else}<BellRing size={17} />{/if} {o.libelle}</span>
          <span class="carte-filtre-detail">{o.detail}</span>
        </button>
      </li>
    {/each}
  </ul>

  <section class={["annee-corps", charge && "charge"]} inert={charge && !panneau}>
    {#if v.sans_annee && (v.onglet === "frais" || v.onglet === "impayes")}
      <ul class="annee-obstacles">
        <li><TriangleAlert size={18} /><span>{v.sans_annee.phrase}</span>
          {#if visibles.includes(v.sans_annee.ecran)}<button type="button" class="secondaire" onclick={() => v?.sans_annee && ouvrir(v.sans_annee.ecran)}>{v.sans_annee.bouton} <ArrowRight size={16} /></button>{/if}</li>
      </ul>
    {/if}

    {#if v.onglet === "frais"}
      {#if v.manquants && !panneau}
        <div class="annee-bloc classes-reprendre">
          <Users size={24} />
          <p>{v.manquants.phrase}</p>
          <button class="principal" disabled={envoi} onclick={() => agir("/bureau/tarifs/rattraper", {})}>{envoi ? "…" : v.manquants.bouton}</button>
        </div>
      {/if}
      {#if refus && !panneau}<Refus message={refus} />{/if}
      {#if panneau === "frais" && !frais}
        {@render formFrais()}
      {:else}
        <button class="carte-filtre annee-nouvelle classes-nouvelle" disabled={envoi} onclick={() => ouvrirFrais(null)}><Plus size={22} /> Ajouter un frais…</button>
      {/if}
      {#each v.frais as f (f.frais)}
        {#if panneau === "frais" && frais?.frais === f.frais}
          {@render formFrais()}
        {:else}
          <article class="annee-bloc tarif-carte">
            <div class="annee-tete">
              <div><h3>{f.libelle}</h3><p class="doux">{f.qui}</p></div>
              <button class="lien" disabled={envoi} onclick={() => ouvrirFrais(f)} aria-label={`Modifier ${f.libelle}`}><Pencil size={15} /> Modifier</button>
              <button class="lien danger" disabled={envoi} onclick={() => { fermer(); frais = f; montrer("retirer-frais"); }} aria-label={`Retirer ${f.libelle}`}><Trash2 size={15} /> Retirer</button>
            </div>
            {#if panneau === "retirer-frais" && frais?.frais === f.frais}
              <form class="annee-retirer annee-panneau" onsubmit={(ev) => { ev.preventDefault(); agir("/bureau/tarifs/activer", { frais: f.frais, version: fraisLu(), actif: false }); }}>
                <p>{f.retirer}</p>
                {@render boutons("Retirer ce frais")}
              </form>
            {/if}
            {#if f.alerte}<p class="annee-alerte"><TriangleAlert size={16} /> {f.alerte}</p>{/if}
            {#if f.tarifs.length}
              <ul class="classes-liste">
                {#each f.tarifs as t (t.tarif)}
                  <li>
                    {#if panneau === "montant" && tarif?.tarif === t.tarif}
                      {@render formMontant()}
                    {:else if panneau === "retirer-montant" && tarif?.tarif === t.tarif}
                      <form class="annee-retirer annee-panneau" onsubmit={(ev) => { ev.preventDefault(); agir("/bureau/tarifs/retirer", { tarif: t.tarif, version: tarifLu() }); }}>
                        <p>Retirer le montant de {t.montant} ({t.pour}) ?</p>
                        {@render boutons("Retirer ce montant")}
                      </form>
                    {:else}
                      <div class="classes-ligne tarif-ligne">
                        <div>
                          <strong>{t.pour}</strong>
                          <span class="tarif-somme">{t.montant}</span>
                          <span class={t.sans_date ? "annee-alerte" : "doux"}>{#if t.sans_date}<TriangleAlert size={15} />{/if} {t.dates}</span>
                        </div>
                        {#if v.peut_chiffrer}
                          <button class="lien" disabled={envoi} onclick={() => ouvrirMontant(f, t)} aria-label={`Modifier le montant : ${f.libelle}, ${t.pour}`}><Pencil size={15} /> Modifier</button>
                          {#if t.peut_retirer}<button class="lien danger" disabled={envoi} onclick={() => { fermer(); tarif = t; montrer("retirer-montant"); }} aria-label={`Retirer le montant : ${f.libelle}, ${t.pour}`}><Trash2 size={15} /> Retirer</button>{/if}
                        {/if}
                      </div>
                    {/if}
                  </li>
                {/each}
              </ul>
            {/if}
            {#if f.a_savoir}<p class="doux tarif-savoir"><Info size={16} /> {f.a_savoir}</p>{/if}
            {#if panneau === "montant" && !tarif && frais?.frais === f.frais}
              {@render formMontant()}
            {:else if v.peut_chiffrer && f.libres.length}
              <button class={f.tarifs.length ? "lien" : "principal annee-ouvrir"} disabled={envoi} onclick={() => ouvrirMontant(f, null)}><Plus size={16} /> {f.tarifs.length ? "Un autre montant pour un cycle ou un niveau" : "Fixer le montant"}</button>
            {/if}
          </article>
        {/if}
      {/each}
      {#if v.retires.length}
        <article class="annee-bloc">
          <h3><Undo2 size={18} /> Frais retirés</h3>
          <ul class="classes-liste">
            {#each v.retires as r (r.frais)}
              <li><div class="classes-ligne"><div><strong>{r.libelle}</strong></div><button class="lien" disabled={envoi} onclick={() => agir("/bureau/tarifs/activer", { frais: r.frais, version: r.version, actif: true })} aria-label={`Remettre ${r.libelle}`}><Undo2 size={15} /> Remettre</button></div></li>
            {/each}
          </ul>
        </article>
      {/if}
    {:else if v.onglet === "reductions"}
      {#if panneau === "reduction" && !reduction}
        {@render formReduction()}
      {:else}
        <button class="carte-filtre annee-nouvelle classes-nouvelle" disabled={envoi} onclick={() => ouvrirReduction(null)}><Plus size={22} /> Ajouter une réduction…</button>
      {/if}
      {#if !v.reductions.length && !panneau}<div class="vide"><Percent size={34} /><p>Aucune réduction : chaque élève paie le montant entier.</p></div>{/if}
      {#each v.reductions as r (r.reduction)}
        {#if panneau === "reduction" && reduction?.reduction === r.reduction}
          {@render formReduction()}
        {:else}
          <article class="annee-bloc tarif-court">
            {#if panneau === "retirer-reduction" && reduction?.reduction === r.reduction}
              <form class="annee-retirer annee-panneau" onsubmit={(ev) => { ev.preventDefault(); agir("/bureau/tarifs/retirer_reduction", { reduction: r.reduction, version: reductionLue() }); }}>
                <p>Retirer « {r.libelle} » ? Les élèves qui l'ont déjà la gardent.</p>
                {@render boutons("Retirer")}
              </form>
            {:else}
              <div class="classes-ligne">
                <div><strong>{r.libelle}</strong><span class="doux">{r.detail}</span></div>
                <button class="lien" disabled={envoi} onclick={() => ouvrirReduction(r)} aria-label={`Modifier ${r.libelle}`}><Pencil size={15} /> Modifier</button>
                <button class="lien danger" disabled={envoi} onclick={() => { fermer(); reduction = r; montrer("retirer-reduction"); }} aria-label={`Retirer ${r.libelle}`}><Trash2 size={15} /> Retirer</button>
              </div>
            {/if}
          </article>
        {/if}
      {/each}
    {:else if v.onglet === "modes"}
      <form class="formulaire cloture-confirmer" onsubmit={(ev) => { ev.preventDefault(); agir("/bureau/tarifs/modes", { codes: acceptes }); }}>
        <header class="entete">
          <span class="pastille-icone"><CreditCard size={24} /></span>
          <div><h1>Comment les familles peuvent payer</h1><p>La caisse ne propose que ce qui est coché.</p></div>
        </header>
        <div class="corps">
          <div class="personnel-roles">
            {#each v.modes as m (m.code)}
              <button type="button" class={["personnel-role", acceptes.includes(m.code) && "choisie"]} role="checkbox" aria-checked={acceptes.includes(m.code)} onclick={() => (acceptes = acceptes.includes(m.code) ? acceptes.filter((c) => c !== m.code) : [...acceptes, m.code])}>
                <span class="personnel-coche">{#if acceptes.includes(m.code)}<Check size={15} />{/if}</span>
                <span><strong>{m.libelle}</strong><span class="doux">{m.detail}</span></span>
              </button>
            {/each}
          </div>
          {#if refus}<Refus message={refus} />{/if}
          {#if modesChanges}
            <div class="panneau-actions">
              <button type="button" class="secondaire" disabled={envoi} onclick={() => { refus = ""; if (v) poser(v); }}><X size={16} /> Annuler</button>
              <button class="principal" disabled={envoi}><Check size={18} /> {envoi ? "…" : "Enregistrer"}</button>
            </div>
          {/if}
        </div>
      </form>
    {:else}
      {#if panneau === "regle" && !regle}
        {@render formRegle()}
      {:else if v.peut_chiffrer}
        <button class="carte-filtre annee-nouvelle classes-nouvelle" disabled={envoi} onclick={() => ouvrirRegle(null)}><Plus size={22} /> Ajouter une règle…</button>
      {/if}
      {#if v.sans_regle && !panneau}<div class="vide"><CircleCheck size={34} /><p>{v.sans_regle}</p></div>{/if}
      {#each v.regles as r (r.regle)}
        {#if panneau === "regle" && regle?.regle === r.regle}
          {@render formRegle()}
        {:else}
          <article class="annee-bloc tarif-court">
            {#if panneau === "retirer-regle" && regle?.regle === r.regle}
              <form class="annee-retirer annee-panneau" onsubmit={(ev) => { ev.preventDefault(); agir("/bureau/tarifs/retirer_regle", { regle: r.regle, version: regleLue() }); }}>
                <p>Retirer cette règle ? Ce qu'elle bloque aujourd'hui ne le sera plus.</p>
                {@render boutons("Retirer")}
              </form>
            {:else}
              <div class="classes-ligne tarif-regle">
                <div><strong>{r.titre}</strong><span class="doux">{r.detail}</span></div>
                {#if v.peut_chiffrer}
                  <button class="lien" disabled={envoi} onclick={() => ouvrirRegle(r)} aria-label={`Modifier : ${r.titre}, ${r.detail}`}><Pencil size={15} /> Modifier</button>
                  <button class="lien danger" disabled={envoi} onclick={() => { fermer(); regle = r; montrer("retirer-regle"); }} aria-label={`Retirer : ${r.titre}, ${r.detail}`}><Trash2 size={15} /> Retirer</button>
                {/if}
              </div>
            {/if}
          </article>
        {/if}
      {/each}
    {/if}
  </section>
{/if}
