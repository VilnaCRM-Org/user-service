<?php

declare(strict_types=1);

namespace App\OAuth\Application\Provider;

use ApiPlatform\Metadata\Operation;
use ApiPlatform\State\ProviderInterface;
use App\OAuth\Application\DTO\SocialIdentityPayload;
use App\OAuth\Application\Factory\OAuthProviderFactory;
use App\OAuth\Application\Factory\SocialIdentityPayloadFactory;
use App\OAuth\Domain\Repository\SocialIdentityRepositoryInterface;
use App\User\Application\Resolver\CurrentUserIdentityResolver;

/**
 * Reads one linked provider of the authenticated user, or null.
 *
 * The id of a linked provider is its name, so the lookup is always scoped to
 * the owner taken from the access token: an id that names a provider the caller
 * did not link, or one linked only by another user, resolves to null.
 *
 * GraphQL item queries read before the operation's security is checked, so a
 * request without a token also resolves to null here and is then refused by
 * the `is_granted('ROLE_USER')` security of the operation.
 *
 * @implements ProviderInterface<SocialIdentityPayload>
 */
final readonly class SocialIdentityItemProvider implements ProviderInterface
{
    public function __construct(
        private SocialIdentityRepositoryInterface $socialIdentityRepository,
        private SocialIdentityPayloadFactory $payloadFactory,
        private CurrentUserIdentityResolver $currentUserIdentityResolver,
        private OAuthProviderFactory $providerFactory,
    ) {
    }

    /**
     * @param array<string, string|int> $uriVariables
     * @param array<string, string|int|bool|array<string, string|int>> $context
     */
    #[\Override]
    public function provide(
        Operation $operation,
        array $uriVariables = [],
        array $context = []
    ): ?SocialIdentityPayload {
        $userId = $this->currentUserIdentityResolver->findUserId();
        $name = $this->requestedProvider($uriVariables, $context);
        if ($userId === null || trim($name) === '') {
            return null;
        }

        $identity = $this->socialIdentityRepository->findByUserIdAndProvider(
            $userId,
            $this->providerFactory->create($name),
        );

        return $identity === null ? null : $this->payloadFactory->create($identity);
    }

    /**
     * @param array<string, string|int> $uriVariables
     * @param array<string, string|int|bool|array<string, string|int>> $context
     */
    private function requestedProvider(array $uriVariables, array $context): string
    {
        $args = $context['args'] ?? [];
        $id = $uriVariables['id'] ?? (is_array($args) ? ($args['id'] ?? null) : null);

        return is_string($id) ? basename($id) : '';
    }
}
