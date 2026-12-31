<script lang="ts">
  // L'icône d'une rubrique, d'un choix ou d'un bouton, par son `genre`.
  import { icone } from "../lib/icones";
  let { genre, size = 20 }: { genre: string; size?: number } = $props();
  const Dessin = $derived(icone(genre));
</script>

<Dessin {size} />
