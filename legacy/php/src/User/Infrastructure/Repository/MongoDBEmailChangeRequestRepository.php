<?php

declare(strict_types=1);

namespace App\User\Infrastructure\Repository;

use App\User\Domain\Entity\EmailChangeRequest;
use App\User\Domain\Repository\EmailChangeRequestRepositoryInterface;
use Doctrine\Bundle\MongoDBBundle\ManagerRegistry;
use Doctrine\Bundle\MongoDBBundle\Repository\ServiceDocumentRepository;
use Doctrine\ODM\MongoDB\DocumentManager;

/**
 * @extends ServiceDocumentRepository<EmailChangeRequest>
 */
final class MongoDBEmailChangeRequestRepository extends ServiceDocumentRepository implements
    EmailChangeRequestRepositoryInterface
{
    public function __construct(
        private readonly DocumentManager $documentManager,
        ManagerRegistry $registry,
    ) {
        parent::__construct($registry, EmailChangeRequest::class);
    }

    #[\Override]
    public function save(EmailChangeRequest $request): void
    {
        $this->documentManager->persist($request);
        $this->documentManager->flush();
    }

    #[\Override]
    public function consumeByConfirmationToken(string $plainToken): ?EmailChangeRequest
    {
        return $this->consumeByTokenHash('confirmationTokenHash', $plainToken);
    }

    #[\Override]
    public function consumeByCancellationToken(string $plainToken): ?EmailChangeRequest
    {
        return $this->consumeByTokenHash('cancellationTokenHash', $plainToken);
    }

    #[\Override]
    public function findByUserId(string $userId): ?EmailChangeRequest
    {
        return $this->findOneBy(['userID' => $userId], ['createdAt' => 'DESC']);
    }

    #[\Override]
    public function deleteByUserId(string $userId): void
    {
        $this->createQueryBuilder()
            ->remove()
            ->field('userID')->equals($userId)
            ->getQuery()
            ->execute();
    }

    private function consumeByTokenHash(string $field, string $plainToken): ?EmailChangeRequest
    {
        $request = $this->createQueryBuilder()
            ->findAndRemove()
            ->field($field)->equals(hash('sha256', $plainToken))
            ->getQuery()
            ->execute();

        return $request instanceof EmailChangeRequest ? $request : null;
    }
}
