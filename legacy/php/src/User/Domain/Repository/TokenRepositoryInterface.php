<?php

declare(strict_types=1);

namespace App\User\Domain\Repository;

use App\User\Domain\Entity\ConfirmationToken;
use App\User\Domain\Entity\ConfirmationTokenInterface;

/**
 * @extends RepositoryInterface<ConfirmationToken>
 */
interface TokenRepositoryInterface extends RepositoryInterface
{
    /**
     * @param ConfirmationToken $entity
     */
    #[\Override]
    public function save(object $entity): void;

    /**
     * @param string $id plaintext token as received from the client; it is
     *                   hashed before the lookup
     */
    #[\Override]
    public function find(string $id): ?ConfirmationTokenInterface;

    /**
     * @param string $tokenHash stored digest of the token (for example taken
     *                          from a domain event), never hashed again
     */
    public function findByHash(string $tokenHash): ?ConfirmationTokenInterface;

    public function findByUserId(string $userID): ?ConfirmationTokenInterface;

    /**
     * @param ConfirmationToken $entity
     */
    #[\Override]
    public function delete(object $entity): void;
}
