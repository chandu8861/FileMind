//! Clustering: HDBSCAN and K-means for document grouping

use filemind_core::{FileMindError, Result};
use hdbscan::{DistanceMetric, Hdbscan, HdbscanHyperParams};
use ndarray::{Array2, ArrayView2};
use rand::rngs::StdRng;
use rand::Rng;
use rand::SeedableRng;
use std::collections::{HashMap, HashSet};

/// Clustering algorithm
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClusteringAlgorithm {
    /// HDBSCAN - hierarchical density-based clustering
    Hdbscan,
    /// K-means - centroid-based clustering
    KMeans,
    /// Auto - choose based on data size
    Auto,
}

/// PCA dimensionality-reduction policy applied before HDBSCAN.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PcaTarget {
    /// Adaptive: reduce to `min(15, n - 1)` dims when `n >= 20`; bypass for smaller corpora.
    Adaptive,
    /// Explicit fixed target dimensionality.
    Fixed(usize),
    /// Disabled: cluster in the original embedding space.
    Off,
}

/// Clusterer for grouping similar documents
#[derive(Debug)]
pub struct Clusterer {
    algorithm: ClusteringAlgorithm,
    min_cluster_size: usize,
    min_samples: usize,
    max_clusters: Option<usize>,
    seed: Option<u64>,
    /// Cosine similarity threshold for incremental assignment (0.0-1.0)
    incremental_threshold: f32,
    /// Maximum fraction of unclustered items before full re-cluster (0.0-1.0)
    re_cluster_threshold: f32,
    /// PCA target dimensionality applied before HDBSCAN.
    pca_target: PcaTarget,
}

impl Clusterer {
    /// Create a new clusterer
    pub fn new() -> Self {
        Self {
            algorithm: ClusteringAlgorithm::Auto,
            min_cluster_size: 5,
            min_samples: 3,
            max_clusters: None,
            seed: None,
            incremental_threshold: 0.85, // Default: assign if cosine >= 0.85
            re_cluster_threshold: 0.15,  // Re-cluster if >15% unclustered
            pca_target: PcaTarget::Adaptive, // adaptive PCA before HDBSCAN
        }
    }

    /// Create with custom parameters
    pub fn with_params(
        algorithm: ClusteringAlgorithm,
        min_cluster_size: usize,
        min_samples: usize,
        max_clusters: Option<usize>,
    ) -> Self {
        Self {
            algorithm,
            min_cluster_size,
            min_samples,
            max_clusters,
            seed: None,
            incremental_threshold: 0.85,
            re_cluster_threshold: 0.15,
            pca_target: PcaTarget::Adaptive,
        }
    }

    /// Set the PCA target dimensionality applied before HDBSCAN.
    /// `Some(k)` uses a fixed target; `None` disables PCA (cluster in the original
    /// space). The default is adaptive (`min(15, n-1)` when `n >= 20`).
    pub fn with_pca(mut self, target: Option<usize>) -> Self {
        self.pca_target = match target {
            Some(k) => PcaTarget::Fixed(k),
            None => PcaTarget::Off,
        };
        self
    }

    /// Use adaptive PCA before HDBSCAN (`min(15, n-1)` dims when `n >= 20`).
    pub fn with_adaptive_pca(mut self) -> Self {
        self.pca_target = PcaTarget::Adaptive;
        self
    }

    /// Create with a fixed seed for deterministic results (useful for testing)
    pub fn with_seed(mut self, seed: u64) -> Self {
        self.seed = Some(seed);
        self
    }

    /// Get cluster labels for embeddings (main clustering interface)
    pub async fn get_labels(&self, embeddings: &[Vec<f32>]) -> Result<Vec<i32>> {
        if embeddings.is_empty() {
            return Ok(Vec::new());
        }

        let n = embeddings.len();
        let dim = embeddings[0].len();

        let data = Array2::from_shape_vec((n, dim), embeddings.iter().flatten().copied().collect())
            .map_err(|e| FileMindError::ml(format!("Failed to create embedding array: {}", e)))?;

        match self.algorithm {
            ClusteringAlgorithm::Auto => {
                if n < 100 {
                    self.kmeans_cluster(&data.view())
                } else {
                    self.hdbscan_cluster(&data.view())
                }
            }
            ClusteringAlgorithm::KMeans => self.kmeans_cluster(&data.view()),
            ClusteringAlgorithm::Hdbscan => self.hdbscan_cluster(&data.view()),
        }
    }

    /// K-means clustering
    fn kmeans_cluster(&self, data: &ArrayView2<f32>) -> Result<Vec<i32>> {
        let n = data.nrows();
        let dim = data.ncols();

        // Determine number of clusters
        let k = self
            .max_clusters
            .unwrap_or_else(|| {
                // Heuristic: sqrt(n/2)
                ((n as f32 / 2.0).sqrt().ceil() as usize).max(2).min(n)
            })
            .min(n);

        // Initialize centroids using k-means++
        let mut centroids = self.kmeans_plusplus_init(data, k)?;

        let mut labels = vec![-1i32; n];
        let mut prev_labels = labels.clone();

        // Iterate
        for _ in 0..100 {
            // Max iterations
            // Assign points to nearest centroid
            for (i, labels_i) in labels.iter_mut().enumerate().take(n) {
                let point = data.row(i);
                let mut best_dist = f32::INFINITY;
                let mut best_k = 0;

                for (k_idx, centroid) in centroids.iter().enumerate() {
                    let dist = Self::euclidean_distance_squared(&point, centroid);
                    if dist < best_dist {
                        best_dist = dist;
                        best_k = k_idx;
                    }
                }
                *labels_i = best_k as i32;
            }

            // Check convergence
            if labels == prev_labels {
                break;
            }
            prev_labels = labels.clone();

            // Update centroids
            let mut new_centroids = vec![vec![0.0f32; dim]; k];
            let mut counts = vec![0usize; k];

            for (i, &label) in labels.iter().enumerate().take(n) {
                let k_idx = label as usize;
                let point = data.row(i);
                for j in 0..dim {
                    new_centroids[k_idx][j] += point[j];
                }
                counts[k_idx] += 1;
            }

            for k_idx in 0..k {
                if counts[k_idx] > 0 {
                    let denom = counts[k_idx] as f32;
                    for val in new_centroids[k_idx].iter_mut().take(dim) {
                        *val /= denom;
                    }
                } else {
                    // Reinitialize empty cluster
                    new_centroids[k_idx] = data.row(rand::random::<usize>() % n).to_vec();
                }
            }

            centroids = new_centroids;
        }

        // Filter small clusters
        let cluster_sizes: HashMap<i32, usize> =
            labels.iter().copied().fold(HashMap::new(), |mut acc, l| {
                if l >= 0 {
                    *acc.entry(l).or_default() += 1;
                }
                acc
            });

        // Reassign small clusters to noise (-1)
        for label in &mut labels {
            if *label >= 0 && cluster_sizes.get(label).copied().unwrap_or(0) < self.min_cluster_size
            {
                *label = -1;
            }
        }

        Ok(labels)
    }

    /// HDBSCAN clustering using the hdbscan crate
    fn hdbscan_cluster(&self, data: &ArrayView2<f32>) -> Result<Vec<i32>> {
        let n = data.nrows();
        if n == 0 {
            return Ok(Vec::new());
        }

        // Resolve the PCA target. Adaptive mode reduces to `min(15, n-1)` dims for
        // `n >= 20` and bypasses PCA for smaller corpora (density clustering is
        // already well-behaved there). Row order (and thus label mapping) is
        // preserved by the projection.
        let target = Self::resolve_pca_target(self.pca_target, n);

        let reduced;
        let data = if let Some(target) = target {
            match pca_reduce(data, target)? {
                Some(r) => {
                    reduced = r;
                    reduced.view()
                }
                None => data.view(),
            }
        } else {
            data.view()
        };

        let n = data.nrows();

        // Convert to format expected by hdbscan crate: Vec<Vec<f32>>
        let data_vec: Vec<Vec<f32>> = (0..n).map(|i| data.row(i).to_vec()).collect();

        // Configure HDBSCAN hyperparameters
        let hyper_params = HdbscanHyperParams::builder()
            .min_cluster_size(self.min_cluster_size)
            .min_samples(self.min_samples)
            .dist_metric(DistanceMetric::Euclidean)
            .build();

        // Run HDBSCAN clustering
        let clusterer = Hdbscan::new(&data_vec, hyper_params);
        let result = clusterer
            .cluster()
            .map_err(|e| FileMindError::ml(format!("HDBSCAN clustering failed: {}", e)))?;

        // Convert labels: hdbscan returns -1 for noise, 0+ for clusters
        // The result is already in the format we need (Vec<i32> with -1 for noise)
        Ok(result)
    }

    /// K-means++ initialization
    fn kmeans_plusplus_init(&self, data: &ArrayView2<f32>, k: usize) -> Result<Vec<Vec<f32>>> {
        let n = data.nrows();
        let mut centroids = Vec::with_capacity(k);

        // Create RNG - seeded if seed is provided, otherwise use system RNG
        let mut rng: StdRng = if let Some(seed) = self.seed {
            StdRng::seed_from_u64(seed)
        } else {
            StdRng::from_entropy()
        };

        // First centroid: random
        centroids.push(data.row(rng.gen_range(0..n)).to_vec());

        for _ in 1..k {
            // Compute distances to nearest centroid
            let mut distances = vec![f32::INFINITY; n];
            for (i, distances_i) in distances.iter_mut().enumerate().take(n) {
                let point = data.row(i);
                for centroid in &centroids {
                    let dist = Self::euclidean_distance_squared(&point, centroid);
                    if dist < *distances_i {
                        *distances_i = dist;
                    }
                }
            }

            // Sample next centroid with probability proportional to distance squared
            let total: f32 = distances.iter().sum();
            let mut r = rng.gen::<f32>() * total;
            let mut idx = 0;
            for (i, &d) in distances.iter().enumerate() {
                r -= d;
                if r <= 0.0 {
                    idx = i;
                    break;
                }
            }

            centroids.push(data.row(idx).to_vec());
        }

        Ok(centroids)
    }

    /// Euclidean distance
    #[allow(dead_code)]
    fn euclidean_distance(a: &ndarray::ArrayView1<f32>, b: &ndarray::ArrayView1<f32>) -> f32 {
        a.iter()
            .zip(b.iter())
            .map(|(x, y)| (x - y).powi(2))
            .sum::<f32>()
            .sqrt()
    }

    /// Squared Euclidean distance
    fn euclidean_distance_squared(a: &ndarray::ArrayView1<f32>, b: &[f32]) -> f32 {
        a.iter().zip(b.iter()).map(|(x, y)| (x - y).powi(2)).sum()
    }

    /// Compute cluster centroids
    pub fn compute_centroids(
        &self,
        embeddings: &[Vec<f32>],
        labels: &[i32],
    ) -> Result<Vec<Vec<f32>>> {
        if embeddings.is_empty() || labels.is_empty() {
            return Ok(Vec::new());
        }

        let dim = embeddings[0].len();
        let mut cluster_sums: HashMap<i32, Vec<f32>> = HashMap::new();
        let mut cluster_counts: HashMap<i32, usize> = HashMap::new();

        for (emb, &label) in embeddings.iter().zip(labels.iter()) {
            if label >= 0 {
                let sum = cluster_sums.entry(label).or_insert_with(|| vec![0.0; dim]);
                for (i, &val) in emb.iter().enumerate() {
                    sum[i] += val;
                }
                *cluster_counts.entry(label).or_default() += 1;
            }
        }

        let mut centroids = Vec::new();
        for (label, sum) in cluster_sums {
            let count = cluster_counts[&label] as f32;
            let mut centroid = sum;
            for val in &mut centroid {
                *val /= count;
            }
            centroids.push(centroid);
        }

        Ok(centroids)
    }

    /// Incrementally assign new embeddings to existing clusters based on cosine similarity
    /// Returns (labels for new embeddings, updated centroids, whether full re-cluster is recommended)
    pub fn incremental_assign(
        &self,
        new_embeddings: &[Vec<f32>],
        existing_centroids: &[Vec<f32>],
        existing_labels: &[i32],
    ) -> Result<(Vec<i32>, Vec<Vec<f32>>, bool)> {
        if new_embeddings.is_empty() {
            return Ok((Vec::new(), existing_centroids.to_vec(), false));
        }

        if existing_centroids.is_empty() {
            // No existing clusters, all new embeddings are noise (-1)
            let labels = vec![-1i32; new_embeddings.len()];
            return Ok((labels, Vec::new(), true));
        }

        let dim = new_embeddings[0].len();
        let num_clusters = existing_centroids.len();

        // Normalize centroids for cosine similarity
        let mut normalized_centroids = Vec::with_capacity(num_clusters);
        for centroid in existing_centroids {
            let norm: f32 = centroid.iter().map(|x| x * x).sum::<f32>().sqrt();
            if norm > 0.0 {
                normalized_centroids.push(centroid.iter().map(|x| x / norm).collect::<Vec<f32>>());
            } else {
                normalized_centroids.push(centroid.clone());
            }
        }

        let mut new_labels = Vec::with_capacity(new_embeddings.len());
        let mut cluster_sums: HashMap<i32, Vec<f32>> = HashMap::new();
        let mut cluster_counts: HashMap<i32, usize> = HashMap::new();

        // Initialize with existing centroids and counts
        for &label in existing_labels.iter() {
            if label >= 0 {
                let sum = cluster_sums.entry(label).or_insert_with(|| vec![0.0; dim]);
                let count = cluster_counts.entry(label).or_default();
                for (j, &val) in existing_centroids[label as usize].iter().enumerate() {
                    sum[j] += val * (*count as f32);
                }
                *count += 1;
            }
        }

        let mut assigned_count = 0;
        for emb in new_embeddings {
            // Normalize embedding
            let norm: f32 = emb.iter().map(|x| x * x).sum::<f32>().sqrt();
            let normalized_emb = if norm > 0.0 {
                emb.iter().map(|x| x / norm).collect::<Vec<f32>>()
            } else {
                emb.clone()
            };

            // Find best cluster by cosine similarity
            let mut best_sim = -1.0f32;
            let mut best_cluster = -1i32;

            for (cluster_idx, centroid) in normalized_centroids.iter().enumerate() {
                let sim: f32 = normalized_emb
                    .iter()
                    .zip(centroid.iter())
                    .map(|(a, b)| a * b)
                    .sum();
                if sim > best_sim {
                    best_sim = sim;
                    best_cluster = cluster_idx as i32;
                }
            }

            if best_sim >= self.incremental_threshold && best_cluster >= 0 {
                new_labels.push(best_cluster);
                assigned_count += 1;

                // Update cluster sum
                let sum = cluster_sums
                    .entry(best_cluster)
                    .or_insert_with(|| vec![0.0; dim]);
                let count = cluster_counts.entry(best_cluster).or_default();
                for (j, &val) in emb.iter().enumerate() {
                    sum[j] += val;
                }
                *count += 1;
            } else {
                new_labels.push(-1); // Noise
            }
        }

        // Compute updated centroids
        let mut updated_centroids = Vec::with_capacity(num_clusters);
        for (cluster_idx, centroid) in existing_centroids.iter().enumerate().take(num_clusters) {
            if let (Some(sum), Some(count)) = (
                cluster_sums.get(&(cluster_idx as i32)),
                cluster_counts.get(&(cluster_idx as i32)),
            ) {
                if *count > 0 {
                    let mut new_centroid = sum.clone();
                    let denom = *count as f32;
                    for val in &mut new_centroid {
                        *val /= denom;
                    }
                    updated_centroids.push(new_centroid);
                } else {
                    updated_centroids.push(centroid.clone());
                }
            } else {
                updated_centroids.push(centroid.clone());
            }
        }

        // Check if re-cluster is needed
        let total_new = new_embeddings.len();
        let unclustered = total_new - assigned_count;
        let re_cluster_needed = if total_new > 0 {
            (unclustered as f32 / total_new as f32) > self.re_cluster_threshold
        } else {
            false
        };

        Ok((new_labels, updated_centroids, re_cluster_needed))
    }

    /// Check if incremental clustering should be re-run based on unclustered ratio
    pub fn should_recluster(&self, total_items: usize, unclustered_items: usize) -> bool {
        if total_items == 0 {
            return false;
        }
        (unclustered_items as f32 / total_items as f32) > self.re_cluster_threshold
    }
}

/// Cluster label with top terms from c-TF-IDF
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ClusterLabel {
    pub cluster_id: i32,
    pub label: String,
    pub top_terms: Vec<(String, f32)>,
}

impl Clusterer {
    /// Generate human-readable labels for clusters using c-TF-IDF + KeyBERT approach
    ///
    /// This computes class-based TF-IDF (c-TF-IDF) where each cluster is treated as a "document"
    /// and terms are weighted by their frequency in the cluster vs. across all clusters.
    /// Top terms are extracted as cluster labels (KeyBERT-style).
    pub fn label_clusters(
        &self,
        chunks: &[filemind_extract::DocumentChunk],
        labels: &[i32],
    ) -> Result<Vec<ClusterLabel>> {
        if chunks.is_empty() || labels.is_empty() {
            return Ok(Vec::new());
        }

        // Group chunk texts by cluster
        let mut cluster_texts: HashMap<i32, Vec<String>> = HashMap::new();
        for (chunk, &label) in chunks.iter().zip(labels.iter()) {
            if label >= 0 {
                cluster_texts
                    .entry(label)
                    .or_default()
                    .push(chunk.text.clone());
            }
        }

        if cluster_texts.is_empty() {
            return Ok(Vec::new());
        }

        // Build vocabulary and compute term frequencies per cluster
        let mut cluster_tf: HashMap<i32, HashMap<String, usize>> = HashMap::new();
        let mut doc_freq: HashMap<String, usize> = HashMap::new();

        for (cluster_id, texts) in &cluster_texts {
            let mut tf: HashMap<String, usize> = HashMap::new();
            let mut cluster_terms: HashSet<String> = HashSet::new();

            for text in texts {
                let tokens = Self::tokenize(text);
                for token in tokens {
                    *tf.entry(token.clone()).or_default() += 1;
                    cluster_terms.insert(token);
                }
            }

            // Update document frequency (in how many clusters does this term appear)
            for term in cluster_terms {
                *doc_freq.entry(term).or_default() += 1;
            }

            cluster_tf.insert(*cluster_id, tf);
        }

        let num_clusters = cluster_texts.len() as f32;

        // Compute c-TF-IDF and extract top terms per cluster
        let mut cluster_labels = Vec::new();

        for (cluster_id, tf) in cluster_tf {
            let mut term_scores: Vec<(String, f32)> = tf
                .into_iter()
                .map(|(term, freq)| {
                    let df = doc_freq.get(&term).copied().unwrap_or(1) as f32;
                    // c-TF-IDF: tf * log(1 + num_clusters / df)
                    let ctf_idf = freq as f32 * (1.0 + num_clusters / df).ln();
                    (term, ctf_idf)
                })
                .collect();

            // Sort by c-TF-IDF score descending
            term_scores.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap());

            // Take top 3 terms as label
            let top_terms: Vec<(String, f32)> = term_scores.into_iter().take(3).collect();
            let label = if top_terms.is_empty() {
                format!("cluster_{}", cluster_id)
            } else {
                top_terms
                    .iter()
                    .map(|(t, _)| t.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            };

            cluster_labels.push(ClusterLabel {
                cluster_id,
                label,
                top_terms,
            });
        }

        // Sort by cluster_id for consistent ordering
        cluster_labels.sort_by_key(|l| l.cluster_id);

        Ok(cluster_labels)
    }

    /// Reassign noise points (label < 0) to the nearest cluster centroid when the
    /// cosine similarity clears `threshold` (production default 0.62). Points that
    /// clear no centroid remain `-1` — the "Unsorted" bucket. Returns a new label
    /// vector; the input is not mutated. c-TF-IDF labeling of surviving clusters is
    /// unaffected (callers label only the `>= 0` clusters).
    pub fn reassign_outliers(
        &self,
        embeddings: &[Vec<f32>],
        labels: &[i32],
        threshold: f32,
    ) -> Vec<i32> {
        let mut out = labels.to_vec();
        if embeddings.is_empty() {
            return out;
        }
        // Unique cluster ids, sorted for deterministic centroid ordering.
        let mut cids: Vec<i32> = labels.iter().cloned().filter(|c| *c >= 0).collect();
        cids.sort_unstable();
        cids.dedup();
        if cids.is_empty() {
            return out;
        }
        let dim = embeddings[0].len();
        let mut centroids: Vec<Vec<f32>> = Vec::with_capacity(cids.len());
        for &cid in &cids {
            let mut sum = vec![0.0f32; dim];
            let mut cnt = 0usize;
            for (l, emb) in labels.iter().zip(embeddings.iter()) {
                if *l == cid {
                    for (j, v) in emb.iter().enumerate().take(dim) {
                        sum[j] += v;
                    }
                    cnt += 1;
                }
            }
            if cnt > 0 {
                for v in sum.iter_mut() {
                    *v /= cnt as f32;
                }
            }
            centroids.push(sum);
        }
        for (i, emb) in embeddings.iter().enumerate() {
            if out[i] >= 0 {
                continue;
            }
            let mut best = f32::MIN;
            let mut best_idx = 0usize;
            for (ci, c) in centroids.iter().enumerate() {
                let s = Self::cosine_similarity(emb, c);
                if s > best {
                    best = s;
                    best_idx = ci;
                }
            }
            if best >= threshold {
                out[i] = cids[best_idx];
            }
        }
        out
    }

    /// Resolve the effective PCA target dimensionality for `n` rows.
    /// Adaptive: `min(15, n-1)` when `n >= 20`, otherwise bypass (None).
    fn resolve_pca_target(mode: PcaTarget, n: usize) -> Option<usize> {
        match mode {
            PcaTarget::Off => None,
            PcaTarget::Fixed(k) => Some(k),
            PcaTarget::Adaptive => {
                if n >= 20 {
                    Some(15.min(n - 1))
                } else {
                    None
                }
            }
        }
    }

    /// Cosine similarity between two vectors (0.0 if either is zero-length).
    fn cosine_similarity(a: &[f32], b: &[f32]) -> f32 {
        let mut dot = 0.0f32;
        let mut na = 0.0f32;
        let mut nb = 0.0f32;
        for (x, y) in a.iter().zip(b.iter()) {
            dot += x * y;
            na += x * x;
            nb += y * y;
        }
        if na > 0.0 && nb > 0.0 {
            dot / (na.sqrt() * nb.sqrt())
        } else {
            0.0
        }
    }

    /// Simple tokenizer for c-TF-IDF: lowercase, alphanumeric only, min length 3
    fn tokenize(text: &str) -> Vec<String> {
        text.to_lowercase()
            .split(|c: char| !c.is_alphanumeric())
            .filter(|s| s.len() >= 3)
            .map(|s| s.to_string())
            .collect()
    }
}

impl Default for Clusterer {
    fn default() -> Self {
        Self::new()
    }
}

/// Reduce `data` (n x dim) to at most `target` principal components via PCA.
///
/// Real PCA: mean-center, form the dim x dim covariance matrix, extract the top
/// eigenvectors with power iteration + deflation, then project. Returns `None`
/// (no reduction) when the data is already low-dimensional, too small, or the
/// requested target is not smaller than the current dimensionality.
fn pca_reduce(data: &ArrayView2<f32>, target: usize) -> Result<Option<Array2<f32>>> {
    let n = data.nrows();
    let dim = data.ncols();

    // Skip degenerate / already-low-dimensional cases.
    if n < 3 || dim <= 2 || target < 2 || target >= dim {
        return Ok(None);
    }
    // Guard against pathological cost for very wide inputs.
    if dim > 1024 {
        return Ok(None);
    }

    let k = target.min(dim - 1).min(n - 1).max(1);

    // Mean-center each column.
    let mut mean = vec![0.0f64; dim];
    for i in 0..n {
        for j in 0..dim {
            mean[j] += data[[i, j]] as f64;
        }
    }
    let inv_n = 1.0 / n as f64;
    for m in mean.iter_mut() {
        *m *= inv_n;
    }

    let mut centered = Array2::<f64>::zeros((n, dim));
    for i in 0..n {
        for j in 0..dim {
            centered[[i, j]] = data[[i, j]] as f64 - mean[j];
        }
    }

    // Covariance matrix C = Xc^T Xc / (n - 1)  (dim x dim, symmetric PSD).
    let denom = (n - 1) as f64;
    let mut cov = Array2::<f64>::zeros((dim, dim));
    for a in 0..dim {
        for b in (a + 1)..dim {
            let mut s = 0.0f64;
            for i in 0..n {
                s += centered[[i, a]] * centered[[i, b]];
            }
            s /= denom;
            cov[[a, b]] = s;
            cov[[b, a]] = s;
        }
    }
    for a in 0..dim {
        let mut s = 0.0f64;
        for i in 0..n {
            s += centered[[i, a]] * centered[[i, a]];
        }
        cov[[a, a]] = s / denom;
    }

    // Power iteration with deflation to extract the top-k eigenvectors.
    let mut components: Vec<Vec<f64>> = Vec::with_capacity(k);
    let mut cov_work = cov;
    for _ in 0..k {
        // Deterministic start vector (constant); deflation keeps it orthogonal
        // to previously extracted eigenvectors.
        let mut v = vec![1.0f64; dim];
        let init_norm = (dim as f64).sqrt();
        for x in v.iter_mut() {
            *x /= init_norm;
        }

        for _iter in 0..200 {
            let mut w = vec![0.0f64; dim];
            for a in 0..dim {
                let mut s = 0.0f64;
                for b in 0..dim {
                    s += cov_work[[a, b]] * v[b];
                }
                w[a] = s;
            }
            let w_norm = w.iter().map(|x| x * x).sum::<f64>().sqrt();
            if w_norm < 1e-12 {
                break;
            }
            for a in 0..dim {
                v[a] = w[a] / w_norm;
            }
        }

        // Rayleigh quotient for the eigenvalue.
        let eigenvalue = {
            let mut av = vec![0.0f64; dim];
            for a in 0..dim {
                let mut s = 0.0f64;
                for b in 0..dim {
                    s += cov_work[[a, b]] * v[b];
                }
                av[a] = s;
            }
            let mut q = 0.0f64;
            for a in 0..dim {
                q += v[a] * av[a];
            }
            q
        };

        if eigenvalue.abs() < 1e-12 {
            break;
        }

        // Deflate: C <- C - lambda v v^T
        for a in 0..dim {
            for b in 0..dim {
                cov_work[[a, b]] -= eigenvalue * v[a] * v[b];
            }
        }
        components.push(v);
    }

    if components.is_empty() {
        return Ok(None);
    }

    // Project centered data onto the components: Y = Xc @ V  (n x k).
    let k = components.len();
    let mut out = Array2::<f32>::zeros((n, k));
    for i in 0..n {
        for c in 0..k {
            let mut s = 0.0f64;
            for a in 0..dim {
                s += centered[[i, a]] * components[c][a];
            }
            out[[i, c]] = s as f32;
        }
    }

    Ok(Some(out))
}

#[cfg(test)]
mod tests {
    use super::*;
    use filemind_extract::{ChunkMetadata, ChunkType, DocumentChunk};
    use ndarray::array;

    #[allow(dead_code)]
    fn create_test_chunk(content: &str, file_id: i64) -> DocumentChunk {
        DocumentChunk {
            id: format!("chunk_{}", file_id),
            text: content.to_string(),
            token_count: content.split_whitespace().count(),
            char_count: content.len(),
            start_char: 0,
            end_char: content.len(),
            page_number: None,
            section_path: vec![],
            chunk_type: ChunkType::Paragraph,
            metadata: ChunkMetadata {
                language: None,
                function_name: Some(format!("file_{}", file_id)),
                class_name: None,
                heading_level: None,
                is_continuation: false,
            },
        }
    }

    #[tokio::test]
    async fn test_kmeans_clustering() {
        let clusterer = Clusterer::with_params(ClusteringAlgorithm::KMeans, 2, 1, Some(2));

        // Create well-separated embeddings
        let embeddings = vec![
            vec![1.0, 0.0, 0.0],
            vec![1.1, 0.0, 0.0],
            vec![0.0, 1.0, 0.0],
            vec![0.0, 1.1, 0.0],
        ];

        let labels = clusterer.get_labels(&embeddings).await.unwrap();

        assert_eq!(labels.len(), 4);
        // First two should be in same cluster
        assert_eq!(labels[0], labels[1]);
        // Last two should be in same cluster
        assert_eq!(labels[2], labels[3]);
        // Clusters should be different
        assert_ne!(labels[0], labels[2]);
    }

    #[tokio::test]
    async fn test_auto_clustering_small() {
        let clusterer = Clusterer::new(); // Auto
        let embeddings = vec![vec![1.0, 0.0], vec![0.0, 1.0]];

        let labels = clusterer.get_labels(&embeddings).await.unwrap();
        assert_eq!(labels.len(), 2);
    }

    #[test]
    fn test_compute_centroids() {
        let clusterer = Clusterer::new();
        let embeddings = vec![vec![1.0, 0.0], vec![1.0, 0.0], vec![0.0, 1.0]];
        let labels = vec![0, 0, 1];

        let centroids = clusterer.compute_centroids(&embeddings, &labels).unwrap();

        assert_eq!(centroids.len(), 2);
        // Check both centroids exist (order not guaranteed from HashMap)
        let has_centroid_0 = centroids
            .iter()
            .any(|c| (c[0] - 1.0).abs() < 0.01 && (c[1] - 0.0).abs() < 0.01);
        let has_centroid_1 = centroids
            .iter()
            .any(|c| (c[0] - 0.0).abs() < 0.01 && (c[1] - 1.0).abs() < 0.01);
        assert!(has_centroid_0, "Missing centroid for cluster 0");
        assert!(has_centroid_1, "Missing centroid for cluster 1");
    }

    #[test]
    fn test_euclidean_distance() {
        let a = ndarray::array![1.0, 0.0, 0.0];
        let b = ndarray::array![0.0, 1.0, 0.0];
        let dist = Clusterer::euclidean_distance(&a.view(), &b.view());
        assert!((dist - 1.414).abs() < 0.01);
    }

    #[test]
    fn test_incremental_assign() {
        let clusterer = Clusterer::new();

        // Existing clusters: cluster 0 around [1,0,0], cluster 1 around [0,1,0]
        let existing_centroids = vec![
            vec![1.0, 0.0, 0.0], // Cluster 0
            vec![0.0, 1.0, 0.0], // Cluster 1
        ];
        let existing_labels = vec![0, 0, 1, 1];

        // New embeddings similar to cluster 0
        let new_embeddings = vec![
            vec![1.05, 0.0, 0.0], // Similar to cluster 0
            vec![0.0, 1.05, 0.0], // Similar to cluster 1
            vec![0.0, 0.0, 1.0],  // Different - should be noise
        ];

        let (labels, updated_centroids, re_cluster) = clusterer
            .incremental_assign(&new_embeddings, &existing_centroids, &existing_labels)
            .unwrap();

        assert_eq!(labels.len(), 3);
        assert_eq!(labels[0], 0); // Assigned to cluster 0
        assert_eq!(labels[1], 1); // Assigned to cluster 1
        assert_eq!(labels[2], -1); // Noise

        // Centroids should be updated
        assert_eq!(updated_centroids.len(), 2);

        // Should not need re-cluster (only 1/3 unclustered = 33% > 15% threshold)
        assert!(re_cluster);
    }

    #[test]
    fn test_incremental_assign_no_existing_clusters() {
        let clusterer = Clusterer::new();

        let new_embeddings = vec![vec![1.0, 0.0], vec![0.0, 1.0]];
        let (labels, centroids, re_cluster) = clusterer
            .incremental_assign(&new_embeddings, &[], &[])
            .unwrap();

        assert_eq!(labels.len(), 2);
        assert_eq!(labels, vec![-1, -1]); // All noise
        assert!(centroids.is_empty());
        assert!(re_cluster); // Should re-cluster
    }

    #[test]
    fn test_should_recluster() {
        let clusterer = Clusterer::new(); // re_cluster_threshold = 0.15

        assert!(!clusterer.should_recluster(100, 10)); // 10% < 15%
        assert!(clusterer.should_recluster(100, 20)); // 20% > 15%
        assert!(!clusterer.should_recluster(0, 10)); // 0 items
        assert!(clusterer.should_recluster(10, 2)); // 20% > 15%
    }

    #[test]
    fn test_adaptive_pca_target_resolution() {
        // n >= 20 -> min(15, n-1)
        assert_eq!(
            Clusterer::resolve_pca_target(PcaTarget::Adaptive, 60),
            Some(15)
        );
        assert_eq!(
            Clusterer::resolve_pca_target(PcaTarget::Adaptive, 20),
            Some(15)
        );
        // n < 20 -> bypass (16 is below the adaptive threshold)
        assert_eq!(Clusterer::resolve_pca_target(PcaTarget::Adaptive, 16), None);
        // n < 20 -> bypass
        assert_eq!(Clusterer::resolve_pca_target(PcaTarget::Adaptive, 19), None);
        assert_eq!(Clusterer::resolve_pca_target(PcaTarget::Adaptive, 5), None);
        // Explicit / off
        assert_eq!(
            Clusterer::resolve_pca_target(PcaTarget::Fixed(50), 60),
            Some(50)
        );
        assert_eq!(Clusterer::resolve_pca_target(PcaTarget::Off, 60), None);
    }

    #[test]
    fn test_reassign_outliers_threshold_and_unsorted() {
        let clusterer = Clusterer::new();
        // Two tight clusters around (1,0) and (0,1) plus one far outlier.
        let embeddings = vec![
            vec![1.0, 0.0],
            vec![0.9, 0.1],
            vec![0.0, 1.0],
            vec![0.1, 0.9],
            vec![-1.0, -1.0], // far from both centroids -> stays Unsorted (-1)
        ];
        let labels = vec![0, 0, 1, 1, -1];
        let out = clusterer.reassign_outliers(&embeddings, &labels, 0.62);
        assert_eq!(out[0], 0);
        assert_eq!(out[3], 1);
        // The far outlier clears no centroid at 0.62 -> remains Unsorted.
        assert_eq!(out[4], -1);

        // A near-duplicate of cluster 0's centroid is reassigned at 0.62.
        let embeddings2 = vec![vec![1.0, 0.0], vec![0.0, 1.0], vec![0.95, 0.05]];
        let labels2 = vec![0, 1, -1];
        let out2 = clusterer.reassign_outliers(&embeddings2, &labels2, 0.62);
        assert_eq!(out2[2], 0);
    }

    #[test]
    fn test_pca_reduce_rank_two_dataset() {
        // 6 points in 4-D spanning a 2-D plane (rank 2): p = a*u + b*v.
        let data = array![
            [1.0, 1.0, 1.0, 1.0],
            [2.0, 1.0, 2.0, 1.0],
            [3.0, 1.0, 3.0, 1.0],
            [1.0, 2.0, 1.0, 2.0],
            [2.0, 2.0, 2.0, 2.0],
            [3.0, 2.0, 3.0, 2.0]
        ];
        let reduced = pca_reduce(&data.view(), 2).unwrap().expect("should reduce");
        assert_eq!(reduced.nrows(), 6);
        assert_eq!(reduced.ncols(), 2);

        // Both components carry variance, sorted descending (real PCA).
        let var0 = variance_of_column(&reduced, 0);
        let var1 = variance_of_column(&reduced, 1);
        assert!(var0 > 0.1, "component 0 variance too small: {}", var0);
        assert!(var1 > 0.1, "component 1 variance too small: {}", var1);
        assert!(
            var0 >= var1,
            "components must be variance-sorted: var0={} var1={}",
            var0,
            var1
        );
    }

    #[test]
    fn test_pca_reduce_passthrough_low_dim() {
        // Already 2-D and target 2 => no reduction.
        let data = array![[1.0, 2.0], [3.0, 4.0], [5.0, 6.0]];
        assert!(pca_reduce(&data.view(), 2).unwrap().is_none());
    }

    fn variance_of_column(a: &Array2<f32>, col: usize) -> f64 {
        let n = a.nrows();
        let mean = (0..n).map(|i| a[[i, col]] as f64).sum::<f64>() / n as f64;
        (0..n)
            .map(|i| (a[[i, col]] as f64 - mean).powi(2))
            .sum::<f64>()
            / (n as f64 - 1.0)
    }
}
