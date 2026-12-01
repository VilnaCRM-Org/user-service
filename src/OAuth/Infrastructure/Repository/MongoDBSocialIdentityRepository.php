<?php

declare(strict_types=1);

namespace App\OAuth\Infrastructure\Repository;

use App\OAuth\Domain\Entity\SocialIdentity;
use App\OAuth\Domain\Entity\UnlinkedSocialIdentity;
use App\OAuth\Domain\Exception\ProviderAccountAlreadyLinkedException;
use App\OAuth\Domain\Exception\ProviderAlreadyLinkedException;
use App\OAuth\Domain\Exception\SocialIdentityNotFoundException;
use App\OAuth\Domain\Repository\SocialIdentityRepositoryInterface;
use App\OAuth\Domain\ValueObject\OAuthProvider;
use Doctrine\Bundle\MongoDBBundle\ManagerRegistry;
use Doctrine\Bundle\MongoDBBundle\Repository\ServiceDocumentRepository;
use Doctrine\ODM\MongoDB\DocumentManager;
use Throwable;

/**
 * @extends ServiceDocumentRepository<SocialIdentity>
 *
 * @psalm-suppress UnusedClass - Used via dependency injection
 */
final class MongoDBSocialIdentityRepository extends ServiceDocumentRepository implements
    SocialIdentityRepositoryInterface
{
    private const DUPLICATE_KEY_ERROR_CODE = 11000;
    private const PROVIDER_ACCOUNT_INDEX = 'provider_1_provider_id_1';
    private const USER_PROVIDER_INDEX = 'user_id_1_provider_1';

    public function __construct(
        private readonly DocumentManager $documentManager,
        ManagerRegistry $registry,
    ) {
        parent::__construct($registry, SocialIdentity::class);
    }

    #[\Override]
    public function save(SocialIdentity $socialIdentity): void
    {
        $this->documentManager->persist($socialIdentity);
        $this->flushOrDetach([$socialIdentity], $this->toLinkException(...));
    }

    #[\Override]
    public function findByProviderAndProviderId(
        OAuthProvider $provider,
        string $providerId,
    ): ?SocialIdentity {
        return $this->findOneBy([
            'provider' => (string) $provider,
            'providerId' => $providerId,
        ]);
    }

    #[\Override]
    public function findByUserIdAndProvider(
        string $userId,
        OAuthProvider $provider,
    ): ?SocialIdentity {
        return $this->findOneBy([
            'userId' => $userId,
            'provider' => (string) $provider,
        ]);
    }

    /**
     * @return list<SocialIdentity>
     */
    #[\Override]
    public function findByUserId(string $userId): array
    {
        return array_values($this->findBy(
            ['userId' => $userId],
            ['createdAt' => 'asc'],
        ));
    }

    #[\Override]
    public function delete(SocialIdentity $socialIdentity): void
    {
        $this->documentManager->remove($socialIdentity);
        $this->documentManager->flush();
    }

    #[\Override]
    public function removeAndRecordUnlink(
        SocialIdentity $socialIdentity,
        UnlinkedSocialIdentity $unlinkRecord,
    ): void {
        $this->documentManager->persist($unlinkRecord);
        $this->documentManager->remove($socialIdentity);
        $this->flushOrDetach(
            [$socialIdentity, $unlinkRecord],
            static fn (): Throwable => new SocialIdentityNotFoundException(),
        );
    }

    #[\Override]
    public function restoreAndForgetUnlink(
        SocialIdentity $socialIdentity,
        UnlinkedSocialIdentity $unlinkRecord,
    ): void {
        $this->documentManager->persist($socialIdentity);
        $this->documentManager->remove($unlinkRecord);
        $this->flushOrDetach(
            [$socialIdentity, $unlinkRecord],
            $this->toLinkException(...),
        );
    }

    /**
     * One flush is one unit of work: the ODM runs its inserts before its
     * removals, so a failure in the middle never loses the identity.
     *
     * @param list<object> $documents
     * @param callable(Throwable): Throwable $onDuplicate
     */
    private function flushOrDetach(array $documents, callable $onDuplicate): void
    {
        try {
            $this->documentManager->flush();
        } catch (Throwable $error) {
            foreach ($documents as $document) {
                $this->documentManager->detach($document);
            }

            throw $this->isDuplicateKeyError($error) ? $onDuplicate($error) : $error;
        }
    }

    private function isDuplicateKeyError(Throwable $error): bool
    {
        return $error->getCode() === self::DUPLICATE_KEY_ERROR_CODE
            || str_contains($error->getMessage(), 'E11000');
    }

    /**
     * The unique index that was hit tells which rule the concurrent link broke:
     * the provider account belongs to someone else, or the user already has
     * this provider. A duplicate key of any other index is a real error and is
     * returned as it is.
     */
    private function toLinkException(Throwable $error): Throwable
    {
        $message = $error->getMessage();

        return match (true) {
            str_contains($message, self::PROVIDER_ACCOUNT_INDEX)
                => new ProviderAccountAlreadyLinkedException(),
            str_contains($message, self::USER_PROVIDER_INDEX)
                => new ProviderAlreadyLinkedException(),
            default => $error,
        };
    }
}
