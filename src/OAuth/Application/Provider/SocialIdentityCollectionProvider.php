<?php

declare(strict_types=1);

namespace App\OAuth\Application\Provider;

use ApiPlatform\Metadata\Operation;
use ApiPlatform\State\Pagination\ArrayPaginator;
use ApiPlatform\State\Pagination\Pagination;
use ApiPlatform\State\ProviderInterface;
use App\OAuth\Application\DTO\SocialIdentityPayload;
use App\OAuth\Application\Factory\SocialIdentityPayloadFactory;
use App\OAuth\Domain\Repository\SocialIdentityRepositoryInterface;
use App\User\Application\Resolver\CurrentUserIdentityResolver;

/**
 * Lists the providers linked to the authenticated user, and only theirs.
 *
 * The owner is taken from the access token, never from an argument, so no
 * caller can read another user's linked providers.
 *
 * The result is wrapped in an {@see ArrayPaginator} because the GraphQL
 * collection serializer requires a paginator implementation. The page comes
 * from the request (`first`/`after` or `page`/`itemsPerPage`).
 *
 * @implements ProviderInterface<SocialIdentityPayload>
 */
final readonly class SocialIdentityCollectionProvider implements ProviderInterface
{
    public function __construct(
        private SocialIdentityRepositoryInterface $socialIdentityRepository,
        private SocialIdentityPayloadFactory $payloadFactory,
        private CurrentUserIdentityResolver $currentUserIdentityResolver,
        private Pagination $pagination,
    ) {
    }

    /**
     * @param array<string, mixed> $uriVariables
     * @param array<string, mixed> $context
     */
    #[\Override]
    public function provide(
        Operation $operation,
        array $uriVariables = [],
        array $context = []
    ): ArrayPaginator {
        $payloads = array_map(
            $this->payloadFactory->create(...),
            $this->socialIdentityRepository->findByUserId(
                $this->currentUserIdentityResolver->resolveUserId()
            ),
        );

        return new ArrayPaginator(
            $payloads,
            $this->pagination->getOffset($operation, $context),
            $this->pagination->getLimit($operation, $context),
        );
    }
}
