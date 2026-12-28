<script lang="ts">
  // Un bulletin tel qu'il s'imprime. Avec « saisie », les appréciations permises s'écrivent
  // directement sur la feuille ; à l'impression, rien que du texte.
  import type { Feuille } from "../lib/types";

  let {
    f,
    saisie = false,
    generale = $bindable(""),
    textes = $bindable({}),
  }: { f: Feuille; saisie?: boolean; generale?: string; textes?: Record<string, string> } = $props();
</script>

<article class="papier" aria-label={f.titre}>
  <header class="papier-tete">
    <div>
      <strong class="papier-ecole">{f.ecole}</strong>
      <span>{f.annee}</span>
    </div>
    <h2>{f.titre}</h2>
  </header>

  {#if f.archives}<p class="papier-archives">{f.archives}</p>{/if}

  <div class="papier-eleve">
    <div>
      <strong>{f.nom_affiche}</strong>
      {#if f.matricule}<span>Matricule {f.matricule}</span>{/if}
    </div>
    <div class="papier-classe">
      <strong>{f.classe}</strong>
      <span>{f.niveau}</span>
    </div>
  </div>

  <table class="papier-notes">
    <thead>
      <tr>
        <th>Matière</th><th class="n">Coef.</th><th class="n">Moyenne</th><th class="n">Classe</th>
        {#if f.avec_rang}<th class="n">Rang</th>{/if}
        <th>Appréciation</th>
      </tr>
    </thead>
    <tbody>
      {#each f.matieres as m (m.ligne)}
        <tr>
          <td><strong>{m.matiere}</strong>{#if m.enseignant}<small>{m.enseignant}</small>{/if}</td>
          <td class="n">{m.coefficient ?? "—"}</td>
          <td class="n"><strong>{m.moyenne ?? "—"}</strong>{#if m.note}<small>{m.note}</small>{/if}</td>
          <td class="n">{m.moyenne_classe ?? "—"}</td>
          {#if f.avec_rang}<td class="n">{m.rang ?? "—"}</td>{/if}
          <td class="papier-mot">
            {#if saisie && m.modifiable}
              <input bind:value={textes[m.ligne]} maxlength="120" autocomplete="off" placeholder="Écrire…" aria-label={`Appréciation : ${m.matiere}`} />
            {:else}{m.appreciation ?? ""}{/if}
          </td>
        </tr>
      {/each}
    </tbody>
  </table>

  <div class="papier-bilan">
    <div class="papier-moyenne">
      <span>Moyenne générale</span>
      <strong>{f.moyenne ?? "Sans moyenne"}</strong>
      {#if f.moyenne}<span>{f.bareme}</span>{/if}
    </div>
    <dl>
      {#if f.rang}<dt>Rang</dt><dd>{f.rang}</dd>{/if}
      {#if f.mention}<dt>Mention</dt><dd>{f.mention}</dd>{/if}
      {#if f.distinction}<dt>Distinction</dt><dd><strong>{f.distinction}</strong></dd>{/if}
      {#if f.conduite}<dt>Conduite</dt><dd>{f.conduite}</dd>{/if}
      {#if f.assiduite.length}<dt>Assiduité</dt><dd>{f.assiduite.join(" · ")}</dd>{/if}
      {#if f.sanctions.length}<dt>Sanctions</dt><dd>{f.sanctions.join(" · ")}</dd>{/if}
    </dl>
  </div>
  {#if f.reperes}<p class="papier-reperes">{f.reperes}</p>{/if}

  <section class="papier-generale">
    <h3>Appréciation générale</h3>
    {#if saisie && f.peut_apprecier}
      <textarea id="appreciation-generale" bind:value={generale} rows="2" maxlength="300" placeholder="Écrire l'appréciation de l'élève…" aria-label="Appréciation générale"></textarea>
    {:else}
      <p>{f.appreciation ?? ""}</p>
    {/if}
  </section>

  <footer class="papier-pied">
    <span>Le titulaire</span><span>La direction</span><span>Le parent ou tuteur</span>
  </footer>
  <p class="papier-date">{f.fait_le}</p>
</article>
