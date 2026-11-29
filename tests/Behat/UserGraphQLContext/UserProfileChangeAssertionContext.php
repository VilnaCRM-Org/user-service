<?php

declare(strict_types=1);

namespace App\Tests\Behat\UserGraphQLContext;

use App\Tests\Behat\UserContext\UserContextUserManagementServices;
use App\User\Domain\Entity\User;
use App\User\Domain\Repository\EmailChangeRequestRepositoryInterface;
use Behat\Behat\Context\Context;
use Doctrine\ODM\MongoDB\DocumentManager;
use PHPUnit\Framework\Assert;

/**
 * Assertions on the stored state after a profile change (#518).
 */
final class UserProfileChangeAssertionContext implements Context
{
    /** @var array<string, string> */
    private array $rememberedHashes = [];

    public function __construct(
        private readonly UserGraphQLState $state,
        private readonly UserContextUserManagementServices $userManagement,
        private readonly EmailChangeRequestRepositoryInterface $emailChangeRequests,
        private readonly DocumentManager $documentManager,
    ) {
    }

    /**
     * @Given the password hash of user with id :id is remembered
     */
    public function rememberPasswordHash(string $id): void
    {
        $this->rememberedHashes[$id] = $this->requireUser($id)->getPassword();
    }

    /**
     * @Then the password hash of user with id :id should be unchanged
     */
    public function passwordHashShouldBeUnchanged(string $id): void
    {
        Assert::assertArrayHasKey($id, $this->rememberedHashes, 'The hash was not remembered.');
        Assert::assertSame($this->rememberedHashes[$id], $this->requireUser($id)->getPassword());
    }

    /**
     * @Then user with id :id should have initials :initials
     */
    public function userShouldHaveInitials(string $id, string $initials): void
    {
        Assert::assertSame($initials, $this->requireUser($id)->getInitials());
    }

    /**
     * @Then user with id :id should have email :email
     */
    public function userShouldHaveEmail(string $id, string $email): void
    {
        Assert::assertSame($email, $this->requireUser($id)->getEmail());
    }

    /**
     * @Then user with id :id should have pending email :email
     */
    public function userShouldHavePendingEmail(string $id, string $email): void
    {
        Assert::assertSame($email, $this->requireUser($id)->getPendingEmail());
    }

    /**
     * @Then user with id :id should have no pending email
     */
    public function userShouldHaveNoPendingEmail(string $id): void
    {
        Assert::assertNull($this->requireUser($id)->getPendingEmail());
    }

    /**
     * @Then user with id :id should be confirmed
     */
    public function userShouldBeConfirmed(string $id): void
    {
        Assert::assertTrue($this->requireUser($id)->isConfirmed());
    }

    /**
     * @Then user with id :id should have a known password
     */
    public function userShouldHaveKnownPassword(string $id): void
    {
        Assert::assertTrue($this->requireUser($id)->hasPassword());
    }

    /**
     * @Then user with id :id should have no known password
     */
    public function userShouldHaveNoKnownPassword(string $id): void
    {
        Assert::assertFalse($this->requireUser($id)->hasPassword());
    }

    /**
     * @Then the stored password of user with id :id should be :password
     */
    public function storedPasswordShouldMatch(string $id, string $password): void
    {
        $user = $this->requireUser($id);
        $hasher = $this->userManagement->hasherFactory->getPasswordHasher($user::class);

        Assert::assertTrue($hasher->verify($user->getPassword(), $password));
    }

    /**
     * @Then an email change request of user with id :id to :newEmail should exist
     */
    public function emailChangeRequestShouldExist(string $id, string $newEmail): void
    {
        $request = $this->emailChangeRequests->findByUserId($id);

        Assert::assertNotNull($request, 'No email change request was stored.');
        Assert::assertSame($newEmail, $request->getNewEmail());
        Assert::assertSame($this->requireUser($id)->getEmail(), $request->getOldEmail());
    }

    /**
     * @Then no email change request of user with id :id should exist
     */
    public function noEmailChangeRequestShouldExist(string $id): void
    {
        Assert::assertNull($this->emailChangeRequests->findByUserId($id));
    }

    /**
     * @Then the GraphQL response should mention :text
     */
    public function responseShouldMention(string $text): void
    {
        $content = (string) $this->state->getResponse()->getContent();
        Assert::assertStringContainsString($text, $content);
    }

    /**
     * @Then query response user :field should be :value
     */
    public function queryResponseUserFieldShouldBe(string $field, string $value): void
    {
        $data = json_decode((string) $this->state->getResponse()->getContent(), true);
        Assert::assertIsArray($data);
        $node = $data['data'][$this->state->getQueryName()] ?? null;
        Assert::assertIsArray($node);
        Assert::assertArrayHasKey($field, $node);
        $actual = $node[$field];

        $rendered = is_bool($actual) ? ($actual ? 'true' : 'false') : (string) $actual;
        Assert::assertSame($value, $rendered);
    }

    private function requireUser(string $id): User
    {
        // The web server wrote the change in another process: drop the
        // identity map so the document is read from the database again.
        $this->documentManager->clear();
        $user = $this->userManagement->userRepository->find($id);
        if (!$user instanceof User) {
            throw new \RuntimeException(sprintf('User with id %s was not found.', $id));
        }

        return $user;
    }
}
