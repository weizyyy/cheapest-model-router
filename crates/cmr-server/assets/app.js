'use strict';

(() => {
  const i18n = {
    en: {
      title: 'Cheapest Model Router',
      subtitle: 'OpenRouter Dynamic Lowest-Cost & Cache-Safe Gateway',
      rescanHarnesses: 'Rescan Harnesses',
      refreshCatalog: 'Sync Prices',
      localEndpoints: 'LOCAL MULTI-PROTOCOL GATEWAY ENDPOINTS',
      routingSettings: 'Price Index Filters & Guardrails',
      quantization: 'Quantization',
      quantAny: 'Any',
      quantNot4: 'Exclude 4-bit',
      quantOther: 'Exclude 8-bit & 4-bit',
      cacheTolerance: 'Cache Warning Tolerance (pp)',
      throughputPercentile: 'Throughput Percentile',
      minThroughput: 'Min Throughput (tps, blank = none)',
      noMinPlaceholder: 'No minimum',
      dataPolicy: 'Allowed Data Policies (empty = any)',
      policyPrivate: 'Private',
      policyLogs: 'Logs',
      policyTrain: 'Trains',
      policySafety: 'Safety',
      includeTiers: 'Include non-standard tiers (flex/priority)',
      streamCancel: 'Require stream cancellation',
      providersData: 'Providers Data mode (endpoint cache rate)',
      exclShortfall: 'Pre-exclude below cache threshold',
      rateLimitSection: '429 Rate-Limit Escalation & Pool',
      initialPool: 'Initial Pool Size',
      errNumerator: '429 Trigger Errors',
      errWindow: 'Window Requests',
      cacheGuardSection: 'Cache-Hit Anomaly Guard',
      missNumerator: 'Single-Miss Count',
      missWindow: 'Miss Window',
      minCheckTokens: 'Min Prompt Tokens',
      autoPromote: 'Auto-promote next cheapest within budget cap',
      haltOnAnomaly: 'Halt forwarding & return error code on cache anomaly',
      osPopups: 'Enable native OS popup alerts',
      budgetSection: 'Global Budget Basis & Time-for-Price Policy',
      costBasis: 'Budget Cap Formula Basis',
      basisTotal: 'USD / 1M Total Tokens (In+Out)',
      basisMpi: 'MPI Calculator Cost (USD / 1M Input-Eq)',
      overBudgetMode: 'When Over Period Budget',
      rejectRetry: 'Reject with Retry-After',
      waitCheaper: 'Wait/Queue for Cheaper Window',
      saveSettings: 'Save & Re-rank All Pools',
      selectModel: 'Inspect Model Routing Pool',
      modelFilterPlaceholder: 'Filter or author/slug...',
      loadModel: 'Load Quotes',
      keyReady: 'OpenRouter Key Configured',
      keyPass: 'Using Client Header Key',
      activePoolsMeta: 'Active pools',
      directoryMeta: 'Directory',
      harnessMeta: 'Observed harness records',
      reviewAlert: 'Review Alert',
      escalationBadge: '429 ESCALATION',
      anomalyBadge: 'CACHE ANOMALY',
      escalationBanner: 'Pool hit {errors}/{window} errors. Next #{rank} provider:',
      anomalyBanner: 'Moved',
      toStandby: 'to Standby Pool',
      addCheapestTitle: '{model} — Add #{rank} Cheapest Provider?',
      escalationModalIntro: 'Current pool [{order}] reached {errors}/{window} rate-limit/overload errors (HTTP {status}).',
      candidateLabel: 'Candidate',
      estCostLabel: 'Est. Cost',
      per1mTotalUnit: '/ 1M total tokens',
      unitRatesLabel: 'Unit Rates (In / Cache / Out)',
      policyLabel: 'Policy',
      cacheHitLabel: 'Cache Hit',
      unlistedLabel: 'unlisted',
      addToPoolBtn: 'Add to Provider Pool',
      keepPoolBtn: 'Keep Current Pool',
      anomalyModalTitle: '{model} — Provider Moved to Standby Pool',
      anomalyModalIntro: 'After in-flight requests drained, {provider} ({tag}) was moved to the Standby Pool.',
      triggerLabel: 'Trigger',
      newActiveOrderLabel: 'New Active order',
      autoPromotedLabel: 'Auto-promoted within budget',
      forwardingHaltedNotice: 'Forwarding is HALTED (returning error code to harness).',
      keepExcludedBtn: 'Keep Excluded (Close)',
      restoreEvictedBtn: 'Restore Evicted Provider',
      promoteCandidateBtn: 'Promote',
      resumeForwardingBtn: 'Resume Forwarding',
      noCatalogModels: 'No catalog models loaded yet.',
      haltedBannerPrefix: 'HALTED:',
      workloadMixLabel: 'Workload Mix',
      providersDataTarget: 'Providers Data (target {pct}%)',
      activePeriodLabel: 'Active Period',
      inFlightLabel: 'In-Flight',
      activeCapLabel: 'Active Cap',
      activePoolHeading: 'Active Provider Pool',
      moveToStandbyBtn: 'Move to Standby',
      noActiveProviders: 'No active providers within current filters/budget.',
      standbyHeading: 'Standby Pool (Excluded Providers)',
      manualExclusionReason: 'Manual exclusion',
      restoreToPoolBtn: 'Restore to Pool',
      noStandbyProviders: 'No providers in standby.',
      periodBudgetHeading: 'Per-Model & Per-Period Budget Caps (USD / 1M Tokens)',
      defaultModelCapLabel: 'Default Model Cap ($/1M, blank = uncapped)',
      uncappedPlaceholder: 'Uncapped',
      inheritDefaultPlaceholder: 'Inherit default',
      utcSlotsCapLabel: '{id} ({count} UTC slots) Cap ($/1M)',
      saveModelBudgetBtn: 'Save Model Period Budgets',
      rankedEndpointsHeading: 'All Eligible Ranked Endpoints (Current UTC Period)',
      colEndpoint: 'Endpoint',
      colQuant: 'Quant',
      colPolicy: 'Policy',
      colCacheHit: 'Cache Hit',
      colRates: 'In / Cache / Out',
      colTotalCost: '$/1M Total',
      colMpiCost: 'MPI $/1M',
      colAction: 'Action',
      overCapBadge: 'Over Cap',
      activeBadge: 'Active',
      restoreShortBtn: 'Restore',
      addShortBtn: '+ Pool',
    },
    zh: {
      title: 'Cheapest Model Router 最低价模型路由网关',
      subtitle: '基于 model-price-index 的 OpenRouter 动态比价与缓存守护网关',
      rescanHarnesses: '重新扫描 Harness 用量',
      refreshCatalog: '同步最新报价',
      localEndpoints: '本地多协议原生 API 入口',
      routingSettings: '价格指数筛选项与路由策略',
      quantization: '量化精度',
      quantAny: '不限',
      quantNot4: '排除 4 位',
      quantOther: '排除 8 位和 4 位',
      cacheTolerance: '缓存命中率预警容差（百分点 pp）',
      throughputPercentile: '吞吐量百分位',
      minThroughput: '最低吞吐门槛（tps，留空不限）',
      noMinPlaceholder: '不限',
      dataPolicy: '允许的数据政策（全不选=不限）',
      policyPrivate: '不留存 (Private)',
      policyLogs: '仅日志 (Logs)',
      policyTrain: '允许训练 (Train)',
      policySafety: '安全留存 (Safety)',
      includeTiers: '包含非标准服务档位（flex/priority）',
      streamCancel: '要求支持中断流式传输',
      providersData: '提供商数据模式（使用端点实测命中率）',
      exclShortfall: '预先排除低于缓存阈值的端点',
      rateLimitSection: '429 报错阶梯扩容设置',
      initialPool: '初始供应商库数量',
      errNumerator: '报错触发次数',
      errWindow: '统计窗口请求数',
      cacheGuardSection: '缓存命中率异常隔离（在途请求完成后生效）',
      missNumerator: '单条未命中次数',
      missWindow: '单条统计窗口',
      minCheckTokens: '最小检测输入 Token',
      autoPromote: '未达预算上限时自动顺延添加低价供应商',
      haltOnAnomaly: '命中率异常时停止转发并向 Harness 返回错误码',
      osPopups: '启用系统原生弹窗提醒',
      budgetSection: '每百万总 Token 预算口径与超预算策略',
      costBasis: '预算上限计算口径',
      basisTotal: '美元 / 百万总 Token（输入+输出）',
      basisMpi: '价格指数页面口径（美元 / 百万总输入基准）',
      overBudgetMode: '当前时段超预算策略（时间换价格）',
      rejectRetry: '返回 Retry-After 错误码等待低价时段',
      waitCheaper: '自动挂起排队等待低价时段',
      saveSettings: '保存配置并重算所有供应商库',
      selectModel: '查看与管理模型供应商库',
      modelFilterPlaceholder: '筛选或输入 author/slug...',
      loadModel: '查询模型报价',
      keyReady: '已配置 OpenRouter 密钥',
      keyPass: '透传客户端请求密钥',
      activePoolsMeta: '活跃模型池',
      directoryMeta: '全站名录',
      harnessMeta: '已统计 Harness 记录',
      reviewAlert: '处理提醒',
      escalationBadge: '429 阶梯扩容',
      anomalyBadge: '缓存命中异常',
      escalationBanner: '当前池触发 {errors}/{window} 次过载报错，第 #{rank} 低价候选：',
      anomalyBanner: '已将',
      toStandby: '移入备选库',
      addCheapestTitle: '{model} — 是否添加第 #{rank} 低价供应商？',
      escalationModalIntro: '当前活跃池 [{order}] 达到 {errors}/{window} 次限流/过载报错（HTTP {status}）。',
      candidateLabel: '候选供应商',
      estCostLabel: '估算单价',
      per1mTotalUnit: '/ 百万总 Token',
      unitRatesLabel: '分项费率（输入 / 缓存 / 输出）',
      policyLabel: '数据政策',
      cacheHitLabel: '实测命中率',
      unlistedLabel: '未标注',
      addToPoolBtn: '加入供应商库',
      keepPoolBtn: '暂不添加',
      anomalyModalTitle: '{model} — 异常供应商已移入备选库',
      anomalyModalIntro: '在途请求排空后，已将 {provider}（{tag}）移入备选库。',
      triggerLabel: '触发原因',
      newActiveOrderLabel: '最新活跃 order',
      autoPromotedLabel: '预算内自动顺延补充',
      forwardingHaltedNotice: '已停止向 OpenRouter 转发（向 Harness 返回错误码）。',
      keepExcludedBtn: '保持排除（关闭）',
      restoreEvictedBtn: '手动加回原供应商',
      promoteCandidateBtn: '顺延添加',
      resumeForwardingBtn: '恢复转发',
      noCatalogModels: '暂未加载模型报价目录。',
      haltedBannerPrefix: '已停发熔断：',
      workloadMixLabel: '实测负载比例',
      providersDataTarget: '提供商实测模式（目标 {pct}%）',
      activePeriodLabel: '当前时段',
      inFlightLabel: '在途请求',
      activeCapLabel: '当前预算上限',
      activePoolHeading: '当前活跃供应商池',
      moveToStandbyBtn: '移入备选库',
      noActiveProviders: '当前筛选与预算条件下暂无可用活跃供应商。',
      standbyHeading: '备选库 / 已隔离供应商',
      manualExclusionReason: '手动移入备选库',
      restoreToPoolBtn: '手动恢复',
      noStandbyProviders: '暂无异常隔离供应商。',
      periodBudgetHeading: '本模型各计价时段每百万总 Token 预算上限 ($/1M)',
      defaultModelCapLabel: '默认预算上限 ($/1M，留空不限)',
      uncappedPlaceholder: '不设上限',
      inheritDefaultPlaceholder: '继承默认上限',
      utcSlotsCapLabel: '{id}（{count} 个 UTC 时间片）上限 ($/1M)',
      saveModelBudgetBtn: '保存该模型时段预算上限',
      rankedEndpointsHeading: '当前时段所有符合条件供应商报价排名',
      colEndpoint: '供应商端点',
      colQuant: '量化',
      colPolicy: '数据政策',
      colCacheHit: '实测命中',
      colRates: '输入 / 缓存 / 输出',
      colTotalCost: '$/百万总Token',
      colMpiCost: 'MPI $/百万',
      colAction: '操作',
      overCapBadge: '超预算',
      activeBadge: '使用中',
      restoreShortBtn: '恢复',
      addShortBtn: '+ 入池',
    }
  };

  let lang = localStorage.getItem('cmr-lang') || (navigator.language?.startsWith('zh') ? 'zh' : 'en');
  let appData = null;
  let selectedModelId = localStorage.getItem('cmr-model') || '';
  let activeModalAlertId = null;

  const $ = (id) => document.getElementById(id);
  const t = (k, vars = null) => {
    let s = i18n[lang][k] || i18n.en[k] || k;
    if (vars) {
      for (const [vk, vv] of Object.entries(vars)) {
        s = s.replaceAll(`{${vk}}`, String(vv));
      }
    }
    return s;
  };

  function applyLang() {
    document.documentElement.lang = lang === 'zh' ? 'zh-Hans' : 'en';
    document.querySelectorAll('[data-i]').forEach((el) => {
      el.textContent = t(el.dataset.i);
    });
    document.querySelectorAll('[data-placeholder]').forEach((el) => {
      el.placeholder = t(el.dataset.placeholder);
    });
    document.querySelectorAll('[data-lang]').forEach((btn) => {
      btn.setAttribute('aria-pressed', String(btn.dataset.lang === lang));
    });
    if (appData) renderAll();
  }

  async function api(path, opts = {}) {
    const resp = await fetch(path, {
      headers: { 'Content-Type': 'application/json' },
      ...opts,
    });
    return resp.json();
  }

  async function loadStatus() {
    appData = await api('/api/admin/status');
    renderAll();
  }

  function offerBasisCost(offer) {
    return appData?.config?.budgets?.cost_basis === 'mpi_calculator_cost'
      ? offer.mpiCostPer1mInput
      : offer.costPer1mTotalTokens;
  }

  function populateConfigForm(cfg) {
    $('cfg-quant').value = cfg.filters.quantization;
    $('cfg-tolerance').value = cfg.filters.cache_warning_tolerance_pp;
    if (cfg.filters.throughput) {
      $('cfg-tp-pct').value = cfg.filters.throughput.percentile;
      $('cfg-tp-min').value = cfg.filters.throughput.minimum_tps;
    } else {
      $('cfg-tp-min').value = '';
    }
    document.querySelectorAll('input[name="policy"]').forEach((cb) => {
      cb.checked = (cfg.filters.data_policies || []).includes(cb.value);
    });
    $('cfg-tiers').checked = cfg.filters.include_non_standard_tiers;
    $('cfg-cancel').checked = cfg.filters.require_stream_cancellation;
    $('cfg-prov-data').checked = cfg.filters.use_providers_data;
    $('cfg-excl-shortfall').checked = cfg.filters.exclude_below_cache_threshold;

    $('cfg-init-pool').value = cfg.escalation.initial_pool_size;
    $('cfg-err-num').value = cfg.escalation.error_threshold_numerator;
    $('cfg-err-den').value = cfg.escalation.error_threshold_denominator;

    $('cfg-miss-num').value = cfg.cache_anomaly.single_miss_numerator;
    $('cfg-miss-den').value = cfg.cache_anomaly.single_miss_denominator;
    $('cfg-min-tok').value = cfg.cache_anomaly.min_prompt_tokens_for_check;
    $('cfg-auto-promote').checked = cfg.cache_anomaly.auto_promote_within_budget;
    $('cfg-halt-anomaly').checked = cfg.cache_anomaly.halt_forwarding_on_anomaly;
    $('cfg-os-popup').checked = cfg.server.enable_os_notifications;

    $('cfg-basis').value = cfg.budgets.cost_basis;
    $('cfg-over-budget').value =
      cfg.budgets.over_budget_behavior?.mode === 'wait_for_cheaper_period' ? 'wait' : 'reject';
  }

  function renderAll() {
    if (!appData) return;
    const keyBadge = $('key-badge');
    keyBadge.textContent = appData.hasApiKey ? t('keyReady') : t('keyPass');
    keyBadge.className = appData.hasApiKey ? 'badge ok' : 'badge';

    const cm = appData.catalogMeta || {};
    const idxPart = cm.indexedModels ? ` · ${t('directoryMeta')}: ${cm.indexedModels}` : '';
    $('catalog-meta').textContent = cm.pricingDate
      ? `${t('activePoolsMeta')}: ${appData.pools.length}${idxPart} · OpenRouter ${cm.pricingDate}`
      : `${t('activePoolsMeta')}: ${appData.pools.length}${idxPart}`;
    const hs = appData.harnessScan || {};
    const byH = Object.entries(hs.recordsByHarness || {}).map(([k, v]) => `${k}:${v}`).join(', ');
    $('harness-meta').textContent = `${t('harnessMeta')}: ${hs.totalRecords || 0}${byH ? ` (${byH})` : ''}`;

    const dl = $('openrouter-models-list');
    if (dl && Array.isArray(appData.availableModels)) {
      dl.replaceChildren(
        ...appData.availableModels.map((m) => {
          const opt = document.createElement('option');
          opt.value = m.id;
          opt.label = m.name;
          return opt;
        })
      );
    }

    populateConfigForm(appData.config);
    renderAlerts();
    renderModelSelect();
    renderSelectedModel();
  }

  function renderAlerts() {
    const unresolved = (appData.alerts || []).filter((a) => !a.resolved);
    const strip = $('alert-strip');
    strip.hidden = unresolved.length === 0;
    strip.replaceChildren(
      ...unresolved.map((alert) => {
        const div = document.createElement('div');
        div.className = 'alert-banner';
        const summary = document.createElement('div');
        if (alert.kind.type === 'rate_limit_escalation') {
          const cand = alert.kind.candidate;
          const bannerText = t('escalationBanner', {
            errors: alert.kind.observed_errors,
            window: alert.kind.window_size,
            rank: alert.kind.candidate_rank,
          });
          summary.innerHTML = `<strong>[${escapeHtml(t('escalationBadge'))} · ${escapeHtml(alert.modelName)}]</strong> ${escapeHtml(bannerText)} <code>${escapeHtml(cand.quote.endpoint.tag)}</code> ($${offerBasisCost(cand).toFixed(4)}/1M)`;
        } else {
          summary.innerHTML = `<strong>[${escapeHtml(t('anomalyBadge'))} · ${escapeHtml(alert.modelName)}]</strong> ${escapeHtml(t('anomalyBanner'))} <code>${escapeHtml(alert.kind.evicted_tag)}</code> ${escapeHtml(t('toStandby'))} (${escapeHtml(alert.kind.trigger_detail)})`;
        }
        const btn = document.createElement('button');
        btn.className = 'btn primary sm';
        btn.textContent = t('reviewAlert');
        btn.onclick = () => openAlertModal(alert);
        div.append(summary, btn);
        return div;
      })
    );

    if (unresolved.length > 0 && !activeModalAlertId) {
      openAlertModal(unresolved[0]);
    }
  }

  function openAlertModal(alert) {
    activeModalAlertId = alert.id;
    const backdrop = $('alert-modal-backdrop');
    backdrop.hidden = false;
    const body = $('modal-body');
    const actions = $('modal-actions');
    actions.replaceChildren();

    const act = async (actionName) => {
      await api(`/api/admin/alerts/${encodeURIComponent(alert.id)}/action`, {
        method: 'POST',
        body: JSON.stringify({ action: actionName }),
      });
      activeModalAlertId = null;
      backdrop.hidden = true;
      await loadStatus();
    };

    if (alert.kind.type === 'rate_limit_escalation') {
      const k = alert.kind;
      const cand = k.candidate;
      $('modal-badge').textContent = t('escalationBadge');
      $('modal-title').textContent = t('addCheapestTitle', {
        model: alert.modelName,
        rank: k.candidate_rank,
      });
      const cacheStr = cand.quote.endpoint.cacheHitRate != null
        ? `${(cand.quote.endpoint.cacheHitRate * 100).toFixed(1)}%`
        : '—';
      const introText = t('escalationModalIntro', {
        order: k.active_order.join(', '),
        errors: k.observed_errors,
        window: k.window_size,
        status: k.last_status_code,
      });
      body.innerHTML = `
        <p>${escapeHtml(introText)}</p>
        <div class="pool-box">
          <strong>#${k.candidate_rank} ${escapeHtml(t('candidateLabel'))}: ${escapeHtml(cand.quote.endpoint.provider)}</strong> (<code>${escapeHtml(cand.quote.endpoint.tag)}</code>)<br>
          ${escapeHtml(t('estCostLabel'))}: <strong>$${cand.costPer1mTotalTokens.toFixed(4)} ${escapeHtml(t('per1mTotalUnit'))}</strong> (MPI: $${cand.mpiCostPer1mInput.toFixed(4)})<br>
          ${escapeHtml(t('unitRatesLabel'))}: $${cand.quote.input} / $${cand.quote.cached} / $${cand.quote.output}<br>
          ${escapeHtml(t('quantization'))}: ${escapeHtml(cand.quote.endpoint.quantization || t('unlistedLabel'))} · ${escapeHtml(t('policyLabel'))}: ${escapeHtml(cand.quote.endpoint.privacy)} · ${escapeHtml(t('cacheHitLabel'))}: ${cacheStr}
        </div>
      `;
      actions.append(
        makeBtn(t('addToPoolBtn'), 'btn primary', () => act('accept_candidate')),
        makeBtn(t('keepPoolBtn'), 'btn', () => act('dismiss_keep_state'))
      );
    } else {
      const k = alert.kind;
      $('modal-badge').textContent = t('anomalyBadge');
      $('modal-title').textContent = t('anomalyModalTitle', { model: alert.modelName });
      const introText = t('anomalyModalIntro', {
        provider: k.evicted_provider_name,
        tag: k.evicted_tag,
      });
      body.innerHTML = `
        <p>${escapeHtml(introText)}</p>
        <div class="pool-box">
          ${escapeHtml(t('triggerLabel'))}: ${escapeHtml(k.trigger_detail)}<br>
          ${escapeHtml(t('newActiveOrderLabel'))}: <code>[${escapeHtml(k.new_active_order.join(', '))}]</code>
          ${k.auto_promoted_tag ? `<br>${escapeHtml(t('autoPromotedLabel'))}: <code>${escapeHtml(k.auto_promoted_tag)}</code>` : ''}
          ${k.forwarding_halted ? `<br><strong style="color:var(--danger)">${escapeHtml(t('forwardingHaltedNotice'))}</strong>` : ''}
        </div>
      `;
      actions.append(
        makeBtn(t('keepExcludedBtn'), 'btn primary', () => act('dismiss_keep_state')),
        makeBtn(t('restoreEvictedBtn'), 'btn', () => act('restore_evicted_provider'))
      );
      if (k.next_candidate && !k.auto_promoted_tag) {
        actions.append(
          makeBtn(
            `${t('promoteCandidateBtn')} ${k.next_candidate.quote.endpoint.tag} ($${offerBasisCost(k.next_candidate).toFixed(4)})`,
            'btn',
            () => act('accept_candidate')
          )
        );
      }
      if (k.forwarding_halted) {
        actions.append(
          makeBtn(t('resumeForwardingBtn'), 'btn danger', () => act('resume_forwarding'))
        );
      }
    }
  }

  function renderModelSelect() {
    const q = ($('model-filter').value || '').toLowerCase().trim();
    const pools = (appData.pools || []).filter((p) =>
      `${p.modelName} ${p.modelId}`.toLowerCase().includes(q)
    );
    const sel = $('model-select');
    if (!pools.some((p) => p.modelId === selectedModelId) && pools.length > 0) {
      selectedModelId = pools[0].modelId;
    }
    sel.replaceChildren(
      ...pools.map((p) => {
        const opt = document.createElement('option');
        opt.value = p.modelId;
        opt.textContent = `${p.modelName} (${p.modelId})`;
        opt.selected = p.modelId === selectedModelId;
        return opt;
      })
    );
  }

  function renderSelectedModel() {
    const box = $('model-detail');
    const pool = (appData.pools || []).find((p) => p.modelId === selectedModelId);
    if (!pool) {
      box.innerHTML = `<p class="muted">${escapeHtml(t('noCatalogModels'))}</p>`;
      return;
    }

    const w = pool.workload;
    const cPct = w.c != null
      ? `${(w.c * 100).toFixed(2)}%`
      : t('providersDataTarget', { pct: (w.targetCacheRatio * 100).toFixed(1) });
    const rPct = `${(w.r * 100).toFixed(2)}%`;

    const orderJson = JSON.stringify(
      { provider: { order: pool.activeOrder, allow_fallbacks: false } },
      null,
      2
    );

    const periods = (appData.periodsByModel || {})[pool.modelId] || [];
    const modelBudgetCfg = (appData.config.budgets.models || {})[pool.modelId] || {
      default_max_usd_per_1m: null,
      period_caps_usd_per_1m: {},
      custom_utc_rules: [],
    };

    const standbyEntries = Object.values(pool.standbyPool || {});
    const isMpiBasis = appData.config.budgets.cost_basis === 'mpi_calculator_cost';

    box.innerHTML = `
      ${pool.halted ? `<div class="alert-banner" style="margin-bottom:12px"><span><strong>${escapeHtml(t('haltedBannerPrefix'))}</strong> ${escapeHtml(pool.halted.reason)}</span><button class="btn primary sm" data-pool-op="resume">${escapeHtml(t('resumeForwardingBtn'))}</button></div>` : ''}
      <div class="pool-box">
        <strong>${escapeHtml(t('workloadMixLabel'))} (${escapeHtml(w.source)}):</strong>
        <code>r = output/input = ${rPct}</code> · <code>c = cached/input = ${escapeHtml(cPct)}</code>
        · ${escapeHtml(t('activePeriodLabel'))}: <code>${escapeHtml(pool.activePeriodId)}</code>
        · ${escapeHtml(t('inFlightLabel'))}: <code>${pool.inFlightCount}</code>
        ${pool.activeBudgetCapUsd != null ? ` · ${escapeHtml(t('activeCapLabel'))}: <code>$${pool.activeBudgetCapUsd.toFixed(4)}/1M</code>` : ''}
      </div>

      <div class="pool-box">
        <strong>${escapeHtml(t('activePoolHeading'))} (<code>provider.order</code>)</strong>
        <code class="json-preview">${escapeHtml(orderJson)}</code>
        <div class="tag-list">
          ${pool.activeOrder.map((tag, i) => `
            <div class="tag-row">
              <span><strong>#${i + 1}</strong> <code>${escapeHtml(tag)}</code></span>
              <button type="button" class="btn sm danger" data-pool-op="exclude" data-tag="${escapeHtml(tag)}">${escapeHtml(t('moveToStandbyBtn'))}</button>
            </div>
          `).join('') || `<span class="muted">${escapeHtml(t('noActiveProviders'))}</span>`}
        </div>
      </div>

      <div class="pool-box">
        <strong>${escapeHtml(t('standbyHeading'))} (${standbyEntries.length})</strong>
        <div class="tag-list">
          ${standbyEntries.map((sb) => `
            <div class="tag-row">
              <div>
                <strong>${escapeHtml(sb.providerName)}</strong> (<code>${escapeHtml(sb.tag)}</code>)
                <div class="muted">${sb.reason.kind === 'cache_hit_anomaly' ? escapeHtml(sb.reason.trigger) : escapeHtml(t('manualExclusionReason'))}</div>
              </div>
              <button type="button" class="btn sm primary" data-pool-op="restore" data-tag="${escapeHtml(sb.tag)}">${escapeHtml(t('restoreToPoolBtn'))}</button>
            </div>
          `).join('') || `<span class="muted">${escapeHtml(t('noStandbyProviders'))}</span>`}
        </div>
      </div>

      <div class="pool-box">
        <strong>${escapeHtml(t('periodBudgetHeading'))}</strong>
        <div class="field-row" style="margin-top:8px">
          <label>
            <span>${escapeHtml(t('defaultModelCapLabel'))}</span>
            <input type="number" step="0.001" min="0" id="model-default-cap" value="${modelBudgetCfg.default_max_usd_per_1m ?? ''}" placeholder="${escapeHtml(t('uncappedPlaceholder'))}">
          </label>
          ${periods.map((p) => `
            <label>
              <span>${escapeHtml(t('utcSlotsCapLabel', { id: p.id, count: p.windows.length }))}</span>
              <input type="number" step="0.001" min="0" data-period-cap="${escapeHtml(p.id)}" value="${(modelBudgetCfg.period_caps_usd_per_1m || {})[p.id] ?? ''}" placeholder="${escapeHtml(t('inheritDefaultPlaceholder'))}">
            </label>
          `).join('')}
        </div>
        <button type="button" id="btn-save-model-budget" class="btn sm primary" style="margin-top:8px">${escapeHtml(t('saveModelBudgetBtn'))}</button>
      </div>

      <h3>${escapeHtml(t('rankedEndpointsHeading'))} (${pool.allOffers.length})</h3>
      <table>
        <thead>
          <tr>
            <th>#</th>
            <th>${escapeHtml(t('colEndpoint'))}</th>
            <th>${escapeHtml(t('colQuant'))}</th>
            <th>${escapeHtml(t('colPolicy'))}</th>
            <th>${escapeHtml(t('colCacheHit'))}</th>
            <th>${escapeHtml(t('colRates'))}</th>
            <th>${escapeHtml(t(isMpiBasis ? 'colMpiCost' : 'colTotalCost'))}</th>
            <th>${escapeHtml(t('colAction'))}</th>
          </tr>
        </thead>
        <tbody>
          ${pool.allOffers.map((o) => {
            const tag = o.quote.endpoint.tag;
            const inActive = pool.activeOrder.includes(tag);
            const inStandby = Boolean((pool.standbyPool || {})[tag]);
            const ch = o.quote.endpoint.cacheHitRate != null ? `${(o.quote.endpoint.cacheHitRate * 100).toFixed(1)}%` : '—';
            const costNum = offerBasisCost(o);
            return `
              <tr>
                <td>#${o.priceRank}</td>
                <td><strong>${escapeHtml(o.quote.endpoint.provider)}</strong><br><code>${escapeHtml(tag)}</code></td>
                <td>${escapeHtml(o.quote.endpoint.quantization || '—')}</td>
                <td>${escapeHtml(o.quote.endpoint.privacy)}</td>
                <td>${ch}${o.cacheShortfall ? ' ⚠' : ''}</td>
                <td>$${o.quote.input} / $${o.quote.cached} / $${o.quote.output}</td>
                <td><strong>$${costNum.toFixed(4)}</strong>${!o.withinBudget ? ` <span class="badge warn">${escapeHtml(t('overCapBadge'))}</span>` : ''}</td>
                <td>
                  ${inActive
                    ? `<span class="badge ok">${escapeHtml(t('activeBadge'))}</span>`
                    : inStandby
                      ? `<button class="btn sm" data-pool-op="restore" data-tag="${escapeHtml(tag)}">${escapeHtml(t('restoreShortBtn'))}</button>`
                      : `<button class="btn sm" data-pool-op="promote" data-tag="${escapeHtml(tag)}">${escapeHtml(t('addShortBtn'))}</button>`}
                </td>
              </tr>
            `;
          }).join('')}
        </tbody>
      </table>
    `;

    box.querySelectorAll('[data-pool-op]').forEach((btn) => {
      btn.addEventListener('click', async () => {
        await api('/api/admin/pools/mutate', {
          method: 'POST',
          body: JSON.stringify({
            modelId: pool.modelId,
            providerTag: btn.dataset.tag || null,
            op: btn.dataset.poolOp,
          }),
        });
        await loadStatus();
      });
    });

    const saveBudgetBtn = $('btn-save-model-budget');
    if (saveBudgetBtn) {
      saveBudgetBtn.addEventListener('click', async () => {
        const cfg = structuredClone(appData.config);
        cfg.budgets.models = cfg.budgets.models || {};
        const defRaw = $('model-default-cap').value.trim();
        const periodCaps = {};
        box.querySelectorAll('[data-period-cap]').forEach((inp) => {
          const v = inp.value.trim();
          if (v !== '' && Number.isFinite(Number(v))) {
            periodCaps[inp.dataset.periodCap] = Number(v);
          }
        });
        cfg.budgets.models[pool.modelId] = {
          default_max_usd_per_1m: defRaw !== '' && Number.isFinite(Number(defRaw)) ? Number(defRaw) : null,
          period_caps_usd_per_1m: periodCaps,
          custom_utc_rules: modelBudgetCfg.custom_utc_rules || [],
        };
        await api('/api/admin/config', { method: 'PUT', body: JSON.stringify(cfg) });
        await loadStatus();
      });
    }
  }

  function makeBtn(label, cls, onClick) {
    const b = document.createElement('button');
    b.type = 'button';
    b.className = cls;
    b.textContent = label;
    b.onclick = onClick;
    return b;
  }

  function escapeHtml(str) {
    return String(str ?? '')
      .replaceAll('&', '&amp;')
      .replaceAll('<', '&lt;')
      .replaceAll('>', '&gt;')
      .replaceAll('"', '&quot;');
  }

  document.querySelectorAll('[data-lang]').forEach((btn) => {
    btn.addEventListener('click', () => {
      lang = btn.dataset.lang;
      localStorage.setItem('cmr-lang', lang);
      applyLang();
    });
  });

  $('model-select').addEventListener('change', (e) => {
    selectedModelId = e.target.value;
    localStorage.setItem('cmr-model', selectedModelId);
    renderSelectedModel();
  });

  $('model-filter').addEventListener('input', () => {
    renderModelSelect();
    renderSelectedModel();
  });

  async function triggerLoadModel() {
    const q = ($('model-filter').value || '').trim();
    if (!q) return;
    await api('/api/admin/models/load', {
      method: 'POST',
      body: JSON.stringify({ query: q }),
    });
    selectedModelId = q;
    await loadStatus();
  }

  $('btn-load-model').addEventListener('click', triggerLoadModel);
  $('model-filter').addEventListener('keydown', (e) => {
    if (e.key === 'Enter') {
      e.preventDefault();
      triggerLoadModel();
    }
  });

  $('btn-rescan').addEventListener('click', async () => {
    await api('/api/admin/harnesses/rescan', { method: 'POST' });
    await loadStatus();
  });

  $('btn-refresh-catalog').addEventListener('click', async () => {
    await api('/api/admin/catalog/refresh', { method: 'POST' });
    await loadStatus();
  });

  $('settings-form').addEventListener('submit', async (e) => {
    e.preventDefault();
    if (!appData) return;
    const cfg = structuredClone(appData.config);
    cfg.filters.quantization = $('cfg-quant').value;
    cfg.filters.cache_warning_tolerance_pp = Number($('cfg-tolerance').value) || 0;
    const tpMin = $('cfg-tp-min').value.trim();
    cfg.filters.throughput = tpMin !== '' && Number.isFinite(Number(tpMin))
      ? { percentile: $('cfg-tp-pct').value, minimum_tps: Number(tpMin) }
      : null;
    cfg.filters.data_policies = [...document.querySelectorAll('input[name="policy"]:checked')].map((c) => c.value);
    cfg.filters.include_non_standard_tiers = $('cfg-tiers').checked;
    cfg.filters.require_stream_cancellation = $('cfg-cancel').checked;
    cfg.filters.use_providers_data = $('cfg-prov-data').checked;
    cfg.filters.exclude_below_cache_threshold = $('cfg-excl-shortfall').checked;

    cfg.escalation.initial_pool_size = Math.max(1, Number($('cfg-init-pool').value) || 2);
    cfg.escalation.error_threshold_numerator = Math.max(1, Number($('cfg-err-num').value) || 1);
    cfg.escalation.error_threshold_denominator = Math.max(1, Number($('cfg-err-den').value) || 5);

    cfg.cache_anomaly.single_miss_numerator = Math.max(1, Number($('cfg-miss-num').value) || 1);
    cfg.cache_anomaly.single_miss_denominator = Math.max(1, Number($('cfg-miss-den').value) || 5);
    cfg.cache_anomaly.min_prompt_tokens_for_check = Math.max(0, Number($('cfg-min-tok').value) || 0);
    cfg.cache_anomaly.auto_promote_within_budget = $('cfg-auto-promote').checked;
    cfg.cache_anomaly.halt_forwarding_on_anomaly = $('cfg-halt-anomaly').checked;
    cfg.server.enable_os_notifications = $('cfg-os-popup').checked;

    cfg.budgets.cost_basis = $('cfg-basis').value;
    const prevWaitSecs = appData.config.budgets.over_budget_behavior?.max_wait_secs || 1800;
    cfg.budgets.over_budget_behavior = $('cfg-over-budget').value === 'wait'
      ? { mode: 'wait_for_cheaper_period', max_wait_secs: prevWaitSecs }
      : { mode: 'reject_with_retry_after' };

    await api('/api/admin/config', { method: 'PUT', body: JSON.stringify(cfg) });
    await loadStatus();
  });

  // Subscribe to real-time SSE events from the Rust router.
  const es = new EventSource('/api/admin/events');
  es.onmessage = async (ev) => {
    try {
      const payload = JSON.parse(ev.data);
      await loadStatus();
      if (payload.event === 'alert_created' && payload.alert) {
        openAlertModal(payload.alert);
      }
    } catch { /* ignore heartbeat */ }
  };

  applyLang();
  loadStatus();
})();
