<?php

declare(strict_types=1);

namespace App\Shared\Application\EventListener;

use App\Shared\Application\Resolver\RateLimit\ApiRateLimitRequestResolver;
use LogicException;
use Psr\Log\LoggerInterface;
use Symfony\Component\HttpFoundation\JsonResponse;
use Symfony\Component\HttpFoundation\Response;
use Symfony\Component\HttpKernel\Event\RequestEvent;
use Symfony\Component\RateLimiter\RateLimit;
use Symfony\Component\RateLimiter\RateLimiterFactory;

final readonly class ApiRateLimitListener
{
    /**
     * @param array<string, RateLimiterFactory> $limiterFactories
     */
    public function __construct(
        private array $limiterFactories,
        private ApiRateLimitRequestResolver $requestMatcher,
        private LoggerInterface $logger,
    ) {
    }

    public function __invoke(RequestEvent $event): void
    {
        if (!$event->isMainRequest()) {
            return;
        }

        $request = $event->getRequest();
        if (!$this->requestMatcher->supports($request)) {
            return;
        }

        $globalTarget = $this->requestMatcher->resolveGlobalLimiter($request);
        if (!$this->consumeLimiter($event, $globalTarget['name'], $globalTarget['key'])) {
            return;
        }

        $immediateTargets = $this->requestMatcher->resolveEndpointLimiters($request);
        if (!$this->consumeTargets($event, $immediateTargets)) {
            return;
        }

        // Deferred targets need a pending-session read, which is only allowed once the
        // IP-keyed tokens above were consumed: the read count is bounded by them.
        $deferredTargets = $this->requestMatcher->resolveDeferredEndpointLimiters($request);
        $this->consumeTargets($event, $deferredTargets);
    }

    /**
     * @param list<array{name: string, key: string}> $targets
     */
    private function consumeTargets(RequestEvent $event, array $targets): bool
    {
        foreach ($targets as $target) {
            if (!$this->consumeLimiter($event, $target['name'], $target['key'])) {
                return false;
            }
        }

        return true;
    }

    private function consumeLimiter(
        RequestEvent $event,
        string $limiterName,
        string $key
    ): bool {
        $rateLimiterFactory = $this->limiterFactories[$limiterName] ?? null;
        if (!$rateLimiterFactory instanceof RateLimiterFactory) {
            throw new LogicException(sprintf('Rate limiter "%s" is not configured.', $limiterName));
        }

        $rateLimit = $rateLimiterFactory->create($key)->consume(1);
        if ($rateLimit->isAccepted()) {
            return true;
        }

        $request = $event->getRequest();
        $this->logger->warning('Rate limit exceeded', [
            'event' => 'api.rate_limit.exceeded',
            'endpoint' => $request->getPathInfo(),
            'method' => $request->getMethod(),
            'ip' => $request->getClientIp() ?? '0.0.0.0',
            'limiter' => $limiterName,
            'timestamp' => time(),
        ]);

        $event->setResponse($this->buildTooManyRequestsResponse($rateLimit));

        return false;
    }

    private function buildTooManyRequestsResponse(RateLimit $rateLimit): JsonResponse
    {
        $retryAfter = max(
            1,
            $rateLimit->getRetryAfter()->getTimestamp() - time()
        );

        return new JsonResponse(
            [
                'type' => '/errors/429',
                'title' => 'Too Many Requests',
                'detail' => 'Rate limit exceeded. Please try again later.',
                'status' => Response::HTTP_TOO_MANY_REQUESTS,
            ],
            Response::HTTP_TOO_MANY_REQUESTS,
            [
                'Content-Type' => 'application/problem+json',
                'Retry-After' => (string) $retryAfter,
            ]
        );
    }
}
