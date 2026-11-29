<?php

declare(strict_types=1);

namespace App\OAuth\Application\Controller;

use App\OAuth\Application\Command\StartSocialLinkCommand;
use App\OAuth\Application\DTO\InitiateOAuthResponse;
use App\OAuth\Application\Factory\OAuthFlowCookieFactory;
use App\Shared\Application\Converter\JsonBodyConverter;
use App\Shared\Domain\Bus\Command\CommandBusInterface;
use App\User\Application\Resolver\CurrentUserIdentityResolver;
use Symfony\Component\HttpFoundation\JsonResponse;
use Symfony\Component\HttpFoundation\Request;
use Symfony\Component\HttpFoundation\Response;
use Symfony\Component\HttpKernel\Attribute\AsController;
use Symfony\Component\HttpKernel\Exception\AccessDeniedHttpException;
use Symfony\Component\HttpKernel\Exception\BadRequestHttpException;

/**
 * Starts the explicit link flow of a signed-in user.
 *
 * A browser redirect cannot carry a Bearer header, so the flow starts with
 * this authenticated call, which returns the provider authorization URL
 * instead of redirecting. The user id is stored in the OAuth state, and the
 * flow-binding cookie ties that state to this browser. The optional JSON body
 * carries the `twoFactorCode` the step-up check requires for 2FA accounts.
 *
 * @psalm-api
 */
#[AsController]
final readonly class SocialLinkStartController
{
    public function __construct(
        private CommandBusInterface $commandBus,
        private OAuthFlowCookieFactory $flowCookieFactory,
        private CurrentUserIdentityResolver $currentUserIdentityResolver,
        private JsonBodyConverter $jsonBodyConverter,
    ) {
    }

    public function __invoke(string $provider, Request $request): Response
    {
        $command = new StartSocialLinkCommand(
            $provider,
            $request->getSchemeAndHttpHost() . '/api/auth/social/' . $provider . '/callback',
            $this->currentUserIdentityResolver->resolveUserId(),
            $this->currentUserIdentityResolver->resolveSessionIdOrFail(),
            $this->resolveTwoFactorCode($request),
        );

        try {
            $this->commandBus->dispatch($command);
        } catch (AccessDeniedHttpException $stepUpRefusal) {
            return $this->createStepUpProblem($stepUpRefusal);
        }

        return $this->createAuthorizationResponse($command->getResponse());
    }

    private function createAuthorizationResponse(
        InitiateOAuthResponse $commandResponse,
    ): JsonResponse {
        $response = new JsonResponse([
            'authorization_url' => $commandResponse->authorizationUrl,
        ]);
        $response->headers->setCookie(
            $this->flowCookieFactory->create($commandResponse->flowBindingToken)
        );
        $response->headers->set('Cache-Control', 'no-store');
        $response->headers->set('Pragma', 'no-cache');

        return $response;
    }

    /**
     * This route is no API Platform operation, so the framework error page would
     * replace the step-up message ("Re-authentication required.") with "Forbidden".
     */
    private function createStepUpProblem(AccessDeniedHttpException $refusal): JsonResponse
    {
        return new JsonResponse(
            [
                'type' => 'https://tools.ietf.org/html/rfc2616#section-10',
                'title' => 'An error occurred',
                'status' => Response::HTTP_FORBIDDEN,
                'detail' => $refusal->getMessage(),
            ],
            Response::HTTP_FORBIDDEN,
            ['Content-Type' => 'application/problem+json']
        );
    }

    private function resolveTwoFactorCode(Request $request): ?string
    {
        $code = $this->decodeBodyOrEmpty($request)['twoFactorCode'] ?? null;

        return is_string($code) ? $code : null;
    }

    /**
     * @return array<int|string, array|scalar|null>
     */
    private function decodeBodyOrEmpty(Request $request): array
    {
        try {
            return $this->jsonBodyConverter->decodeToArray(
                $request->getContent(),
                'Invalid JSON body.'
            );
        } catch (BadRequestHttpException) {
            return [];
        }
    }
}
